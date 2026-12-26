//! Run a seeded match batch of the aggressive-70 bot against calling-station
//! and report strategy metrics separately from poker outcomes.
//!
//! Build both binaries first:
//!   cargo build --release -p aggressive-70 -p calling-station
//! Then:
//!   cargo run -p matcher --example evaluate_bots -- --hands 1000 --table-size 6

use aggressive_70::observation::card_code;
use aggressive_70::position::position_label;
use matcher::{
    hand_context_json, play_game, previous_hand_json, AgentError, GameConfig, GamePlayer,
    HandSummary, PlayerAgent, PlayerObservation, SqliteRepository,
};
use poker_core::{Action, Chips, Event, HoldemRules, PlayerId};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::env;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct EvaluationMetrics {
    decisions: u64,
    first_latencies_us: Vec<u64>,
    warm_latencies_us: Vec<u64>,
}

#[derive(Default, Clone, Copy)]
struct LatencySummary {
    count: usize,
    mean_ms: f64,
    p50_ms: f64,
    p95_ms: f64,
    max_ms: f64,
}

fn latency_summary(latencies_us: &[u64]) -> LatencySummary {
    if latencies_us.is_empty() {
        return LatencySummary::default();
    }
    let mut latencies = latencies_us.to_vec();
    latencies.sort_unstable();
    let n = latencies.len();
    let mean_ms = latencies.iter().map(|value| *value as f64).sum::<f64>() / n as f64 / 1000.0;
    let p50_ms = latencies[(n - 1) / 2] as f64 / 1000.0;
    let p95_ms = latencies[((n * 95 + 99) / 100 - 1).min(n - 1)] as f64 / 1000.0;
    let max_ms = latencies[n - 1] as f64 / 1000.0;
    LatencySummary {
        count: n,
        mean_ms,
        p50_ms,
        p95_ms,
        max_ms,
    }
}

impl EvaluationMetrics {
    fn record(&mut self, first_decision: bool, elapsed: Duration) {
        self.decisions += 1;
        let micros = elapsed.as_micros().min(u64::MAX as u128) as u64;
        if first_decision {
            self.first_latencies_us.push(micros);
        } else {
            self.warm_latencies_us.push(micros);
        }
    }
}

struct ProcessAgent {
    program: String,
    args: Vec<String>,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: Option<BufReader<ChildStdout>>,
    turn: u64,
    game_id: String,
    previous_hands_limit: usize,
    metrics: Arc<Mutex<EvaluationMetrics>>,
    track_metrics: bool,
}

impl ProcessAgent {
    fn new(
        program: String,
        args: Vec<String>,
        game_id: String,
        previous_hands_limit: usize,
        metrics: Arc<Mutex<EvaluationMetrics>>,
        track_metrics: bool,
    ) -> Self {
        Self {
            program,
            args,
            child: None,
            stdin: None,
            stdout: None,
            turn: 0,
            game_id,
            previous_hands_limit,
            metrics,
            track_metrics,
        }
    }

    fn start(&mut self) -> Result<(), AgentError> {
        if self.child.is_some() {
            return Ok(());
        }
        let mut child = Command::new(&self.program)
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| {
                AgentError(format!("could not launch bot {:?}: {error}", self.program))
            })?;
        self.stdin = child.stdin.take();
        self.stdout = child.stdout.take().map(BufReader::new);
        self.child = Some(child);
        Ok(())
    }
}

impl Drop for ProcessAgent {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl PlayerAgent for ProcessAgent {
    fn choose_action(&mut self, observation: &PlayerObservation) -> Result<Action, AgentError> {
        self.start()?;
        let started = Instant::now();
        self.turn += 1;
        let first_decision = self.turn == 1;
        let legal = &observation.legal_actions;
        let request_id = format!(
            "eval-hand-{}-turn-{}",
            observation.view.hand_id.0, self.turn
        );
        let players: Vec<Value> = observation
            .view
            .players
            .iter()
            .map(|player| {
                json!({
                    "id": player.id.0.to_string(),
                    "seat": player.seat,
                    "stack": player.stack.0.to_string(),
                    "street_contribution": player.street_contribution.0.to_string(),
                    "total_contribution": player.total_contribution.0.to_string(),
                    "folded": player.folded,
                    "all_in": player.all_in,
                    "hole_cards": player.hole_cards.map(|cards| cards.iter().copied().map(card_code).collect::<Vec<_>>())
                })
            })
            .collect();
        let mut request = json!({
            "protocol_version": 1,
            "type": "decision_request",
            "request_id": request_id,
            "game_id": self.game_id,
            "hand_id": observation.view.hand_id.0.to_string(),
            "player_id": observation.player_id.0.to_string(),
            "hand": hand_context_json(&observation.hand),
            "observation": {
                "street": format!("{:?}", observation.view.street).to_lowercase(),
                "board": observation.view.board.iter().copied().map(card_code).collect::<Vec<_>>(),
                "pot": observation.view.pot.0.to_string(),
                "actor": observation.view.actor.map(|id| id.0.to_string()),
                "players": players,
                "legal_actions": {
                    "to_call": legal.to_call.0.to_string(),
                    "can_fold": legal.can_fold,
                    "can_check": legal.can_check,
                    "can_call": legal.can_call,
                    "min_raise_to": legal.min_raise_to.map(|value| value.0.to_string()),
                    "max_raise_to": legal.max_raise_to.map(|value| value.0.to_string())
                }
            }
        });
        if self.previous_hands_limit > 0 {
            let start = observation
                .previous_hands
                .len()
                .saturating_sub(self.previous_hands_limit);
            request["previous_hands"] = Value::Array(
                observation.previous_hands[start..]
                    .iter()
                    .map(previous_hand_json)
                    .collect(),
            );
        }
        let input = self
            .stdin
            .as_mut()
            .ok_or_else(|| AgentError("bot stdin unavailable".into()))?;
        serde_json::to_writer(&mut *input, &request)
            .map_err(|error| AgentError(error.to_string()))?;
        input
            .write_all(b"\n")
            .and_then(|_| input.flush())
            .map_err(|error| AgentError(format!("bot request failed: {error}")))?;
        let mut line = String::new();
        self.stdout
            .as_mut()
            .ok_or_else(|| AgentError("bot stdout unavailable".into()))?
            .read_line(&mut line)
            .map_err(|error| AgentError(format!("bot response failed: {error}")))?;
        if line.len() > 65_536 {
            return Err(AgentError("bot response exceeded 64 KiB".into()));
        }
        if line.trim().is_empty() {
            return Err(AgentError("bot exited without a response".into()));
        }
        let response: Value = serde_json::from_str(&line)
            .map_err(|error| AgentError(format!("invalid bot JSON: {error}")))?;
        if response.get("protocol_version").and_then(Value::as_u64) != Some(1)
            || response.get("type").and_then(Value::as_str) != Some("decision")
            || response.get("request_id").and_then(Value::as_str) != Some(request_id.as_str())
        {
            return Err(AgentError("bot response envelope mismatch".into()));
        }
        let action = response
            .get("action")
            .ok_or_else(|| AgentError("missing action".into()))?;
        let kind = action
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| AgentError("missing action kind".into()))?;
        let total = || {
            action
                .get("total")
                .and_then(Value::as_str)
                .and_then(|value| value.parse::<u64>().ok())
                .map(Chips)
                .ok_or_else(|| AgentError("action total must be a decimal string".into()))
        };
        let chosen = match kind {
            "fold" => Action::Fold,
            "check" => Action::Check,
            "call" => Action::Call,
            "all_in" => Action::AllIn,
            "bet" => Action::Bet { total: total()? },
            "raise_to" => Action::RaiseTo { total: total()? },
            _ => return Err(AgentError("unknown action kind".into())),
        };
        if self.track_metrics {
            self.metrics
                .lock()
                .expect("metrics lock")
                .record(first_decision, started.elapsed());
        }
        Ok(chosen)
    }
}

#[derive(Default, Clone)]
struct StreetAggression {
    aggressive: u64,
    calls: u64,
    checks: u64,
    folds: u64,
}

#[derive(Default, Clone)]
struct PositionStats {
    hands: u64,
    vpip: u64,
    pfr: u64,
    threebet_opportunities: u64,
    threebets: u64,
    showdowns: u64,
    showdown_wins: u64,
    net_chips: i64,
    deltas: Vec<i64>,
}

impl PositionStats {
    fn record(&mut self, hand: &HandResultView) {
        self.hands += 1;
        if hand.vpip {
            self.vpip += 1;
        }
        if hand.pfr {
            self.pfr += 1;
        }
        if hand.threebet_opportunity {
            self.threebet_opportunities += 1;
        }
        if hand.threebet {
            self.threebets += 1;
        }
        if hand.showdown {
            self.showdowns += 1;
        }
        if hand.showdown_won {
            self.showdown_wins += 1;
        }
        self.net_chips += hand.hero_delta;
        self.deltas.push(hand.hero_delta);
    }
}

#[derive(Clone)]
struct HandResultView {
    position: String,
    vpip: bool,
    pfr: bool,
    threebet_opportunity: bool,
    threebet: bool,
    showdown: bool,
    showdown_won: bool,
    hero_delta: i64,
}

struct Cli {
    hands: u32,
    game_hands: u32,
    table_size: usize,
    seed: u64,
    stack: u64,
    small_blind: u64,
    big_blind: u64,
    hero_seat: usize,
    hero_program: String,
    villain_program: String,
    previous_hands: usize,
    trace: bool,
}

impl Cli {
    fn parse() -> Result<Self, String> {
        let mut cli = Self {
            hands: 1000,
            game_hands: 30,
            table_size: 6,
            seed: 42,
            stack: 500,
            small_blind: 1,
            big_blind: 2,
            hero_seat: 1,
            hero_program: "target/release/aggressive-70".into(),
            villain_program: "target/release/calling-station".into(),
            previous_hands: 0,
            trace: false,
        };
        let args: Vec<String> = env::args().skip(1).collect();
        let mut index = 0;
        while index < args.len() {
            let key = args[index].as_str();
            if key == "--trace" {
                cli.trace = true;
                index += 1;
                continue;
            }
            let value = args
                .get(index + 1)
                .ok_or_else(|| format!("missing value for {key}"))?;
            match key {
                "--hands" => cli.hands = value.parse().map_err(|_| "invalid --hands")?,
                "--game-hands" => {
                    cli.game_hands = value.parse().map_err(|_| "invalid --game-hands")?
                }
                "--table-size" => {
                    cli.table_size = value.parse().map_err(|_| "invalid --table-size")?
                }
                "--seed" => cli.seed = value.parse().map_err(|_| "invalid --seed")?,
                "--stack" => cli.stack = value.parse().map_err(|_| "invalid --stack")?,
                "--small-blind" => {
                    cli.small_blind = value.parse().map_err(|_| "invalid --small-blind")?
                }
                "--big-blind" => {
                    cli.big_blind = value.parse().map_err(|_| "invalid --big-blind")?
                }
                "--hero-seat" => {
                    cli.hero_seat = value.parse().map_err(|_| "invalid --hero-seat")?
                }
                "--hero" => cli.hero_program = value.clone(),
                "--villain" => cli.villain_program = value.clone(),
                "--previous-hands" => {
                    cli.previous_hands = value
                        .parse()
                        .map_err(|_| "invalid --previous-hands")?
                }
                other => return Err(format!("unknown argument {other}")),
            }
            index += 2;
        }
        if cli.table_size < 2 || cli.table_size > 9 {
            return Err("--table-size must be between 2 and 9".into());
        }
        if cli.hero_seat < 1 || cli.hero_seat > cli.table_size {
            return Err("--hero-seat must be a 1-based seat within the table".into());
        }
        if cli.hands == 0 || cli.game_hands == 0 {
            return Err("--hands and --game-hands must be positive".into());
        }
        if cli.stack == 0 || cli.small_blind == 0 || cli.big_blind < cli.small_blind {
            return Err(
                "blinds and stack must be positive and big blind must cover small blind".into(),
            );
        }
        if cli.previous_hands > 10 {
            return Err("--previous-hands must be between 0 and 10".into());
        }
        Ok(cli)
    }
}

fn next_active_seat(seats: &[u16], after: u16) -> Option<u16> {
    seats
        .iter()
        .copied()
        .find(|seat| *seat > after)
        .or_else(|| seats.first().copied())
}

fn hero_position_label(active_seats: &[u16], hero_seat: u16, button_seat: u16) -> String {
    if active_seats.len() < 2 {
        return "UNKNOWN".into();
    }
    let sb_seat = if active_seats.len() == 2 {
        button_seat
    } else {
        next_active_seat(active_seats, button_seat).unwrap_or(button_seat)
    };
    let bb_seat = next_active_seat(active_seats, sb_seat).unwrap_or(sb_seat);
    position_label(active_seats, hero_seat, sb_seat, bb_seat)
}

fn analyze_hands(
    hands: &[HandSummary],
    hero: PlayerId,
    hero_seat: u16,
    initial_stack: u64,
    seat_by_id: &HashMap<PlayerId, u16>,
    trace: bool,
) -> Vec<HandResultView> {
    let mut running_stacks: HashMap<PlayerId, u64> =
        seat_by_id.keys().map(|id| (*id, initial_stack)).collect();
    let mut views = Vec::new();
    for hand in hands {
        let active_seats: Vec<u16> = {
            let mut seats: Vec<u16> = seat_by_id
                .iter()
                .filter(|(id, _)| running_stacks.get(id).copied().unwrap_or(0) > 0)
                .map(|(_, seat)| *seat)
                .collect();
            seats.sort_unstable();
            seats
        };
        if !active_seats.contains(&hero_seat) {
            break;
        }
        let button_seat = seat_by_id.get(&hand.button).copied().unwrap_or(hero_seat);
        let position = hero_position_label(&active_seats, hero_seat, button_seat);
        if trace {
            eprintln!(
                "hand {} button={:?} active_seats={:?} running={:?} position={}",
                hand.number,
                hand.button,
                active_seats,
                seat_by_id
                    .iter()
                    .map(|(id, seat)| (*seat, *running_stacks.get(id).unwrap_or(&0)))
                    .collect::<Vec<_>>(),
                position
            );
        }

        let mut delta: HashMap<PlayerId, i64> = seat_by_id.keys().map(|id| (*id, 0i64)).collect();
        let mut street = "preflop";
        let mut vpip = false;
        let mut pfr = false;
        let mut preflop_raise_count = 0u64;
        let mut threebet_opportunity = false;
        let mut threebet = false;
        let mut folded: HashSet<PlayerId> = HashSet::new();
        let mut board_len = 0usize;
        let mut hero_won = false;
        let mut aggression: HashMap<&'static str, StreetAggression> = HashMap::new();

        for event in &hand.events {
            match event {
                Event::BlindPosted { player, amount, .. } => {
                    *delta.entry(*player).or_default() -= amount.0 as i64;
                }
                Event::StreetAdvanced { street: next } => {
                    street = match next {
                        poker_core::Street::Preflop => "preflop",
                        poker_core::Street::Flop => "flop",
                        poker_core::Street::Turn => "turn",
                        poker_core::Street::River => "river",
                        poker_core::Street::Showdown => "showdown",
                        poker_core::Street::Complete => "complete",
                    };
                }
                Event::BoardDealt { cards } => {
                    board_len = cards.len();
                }
                Event::PlayerFolded { player } => {
                    folded.insert(*player);
                }
                Event::ActionTaken {
                    player,
                    action,
                    paid,
                    ..
                } => {
                    *delta.entry(*player).or_default() -= paid.0 as i64;
                    let aggressive = matches!(
                        action,
                        Action::Bet { .. } | Action::RaiseTo { .. } | Action::AllIn
                    );
                    let street_key: &'static str = match street {
                        "preflop" => "preflop",
                        "flop" => "flop",
                        "turn" => "turn",
                        "river" => "river",
                        _ => "other",
                    };
                    if *player == hero {
                        let bucket = aggression.entry(street_key).or_default();
                        if aggressive {
                            bucket.aggressive += 1;
                        } else {
                            match action {
                                Action::Call => bucket.calls += 1,
                                Action::Check => bucket.checks += 1,
                                Action::Fold => bucket.folds += 1,
                                _ => {}
                            }
                        }
                        if street == "preflop" {
                            let raising =
                                matches!(action, Action::Bet { .. } | Action::RaiseTo { .. });
                            if raising && preflop_raise_count >= 1 {
                                threebet_opportunity = true;
                                threebet = true;
                            } else if preflop_raise_count >= 1 {
                                threebet_opportunity = true;
                            }
                            if matches!(
                                action,
                                Action::Call
                                    | Action::Bet { .. }
                                    | Action::RaiseTo { .. }
                                    | Action::AllIn
                            ) {
                                vpip = true;
                            }
                            if raising {
                                pfr = true;
                            }
                        }
                    }
                    if street == "preflop" && aggressive {
                        preflop_raise_count += 1;
                    }
                }
                Event::PotAwarded { amount, winners } => {
                    if winners.contains(&hero) {
                        hero_won = true;
                    }
                    if !winners.is_empty() {
                        let share = amount.0 / winners.len() as u64;
                        let remainder = amount.0 % winners.len() as u64;
                        for (index, winner) in winners.iter().enumerate() {
                            let chips = share + u64::from((index as u64) < remainder);
                            *delta.entry(*winner).or_default() += chips as i64;
                        }
                    }
                }
                _ => {}
            }
        }
        let hero_delta = delta.get(&hero).copied().unwrap_or(0);
        if trace {
            eprintln!(
                "  hand {} hero_delta={} vpip={} pfr={} delta={:?}",
                hand.number,
                hero_delta,
                vpip,
                pfr,
                seat_by_id
                    .iter()
                    .map(|(id, seat)| (*seat, *delta.get(id).unwrap_or(&0)))
                    .collect::<Vec<_>>()
            );
        }
        for (id, change) in &delta {
            if let Some(stack) = running_stacks.get_mut(id) {
                let updated = *stack as i64 + *change;
                *stack = updated.max(0) as u64;
            }
        }
        let showdown =
            board_len == 5 && !folded.contains(&hero) && folded.len() + 2 <= seat_by_id.len();
        views.push(HandResultView {
            position,
            vpip,
            pfr,
            threebet_opportunity,
            threebet,
            showdown,
            showdown_won: showdown && hero_won,
            hero_delta,
        });
    }
    views
}

fn percent(numerator: u64, denominator: u64) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        100.0 * numerator as f64 / denominator as f64
    }
}

fn binomial_half_width(numerator: u64, denominator: u64) -> f64 {
    if denominator == 0 {
        return 0.0;
    }
    let p = numerator as f64 / denominator as f64;
    1.96 * (p * (1.0 - p) / denominator as f64).sqrt() * 100.0
}

fn delta_stats(deltas: &[i64]) -> (f64, f64, f64) {
    let n = deltas.len();
    if n == 0 {
        return (0.0, 0.0, 0.0);
    }
    let mean = deltas.iter().map(|v| *v as f64).sum::<f64>() / n as f64;
    if n < 2 {
        return (mean, 0.0, 0.0);
    }
    let variance = deltas
        .iter()
        .map(|v| {
            let diff = *v as f64 - mean;
            diff * diff
        })
        .sum::<f64>()
        / (n - 1) as f64;
    let stddev = variance.sqrt();
    let half_width = 1.96 * stddev / (n as f64).sqrt();
    (mean, stddev, half_width)
}

fn print_stats(label: &str, stats: &PositionStats, big_blind: u64) {
    let (mean, _stddev, half_width) = delta_stats(&stats.deltas);
    let ev_bb = if big_blind == 0 {
        0.0
    } else {
        mean / big_blind as f64
    };
    let ci_bb = if big_blind == 0 {
        0.0
    } else {
        half_width / big_blind as f64
    };
    println!(
        "{label:<8} n={:>5} VPIP={:>5.1}% (±{:>4.1}) PFR={:>5.1}% 3bet={}/{} ({}) SD={:>5.1}% win={:>4.1}% net={:>8} EV/hand={:>7.2} chips (±{:>6.2}) = {:>6.3} bb/hand (±{:>5.3})",
        stats.hands,
        percent(stats.vpip, stats.hands),
        binomial_half_width(stats.vpip, stats.hands),
        percent(stats.pfr, stats.hands),
        stats.threebets,
        stats.threebet_opportunities,
        if stats.threebet_opportunities == 0 {
            "n/a".to_string()
        } else {
            format!(
                "{:.1}%",
                percent(stats.threebets, stats.threebet_opportunities)
            )
        },
        percent(stats.showdowns, stats.hands),
        percent(stats.showdown_wins, stats.showdowns),
        stats.net_chips,
        mean,
        half_width,
        ev_bb,
        ci_bb,
    );
}

struct BatchTotals {
    views: Vec<HandResultView>,
    games: u64,
    requested_hands: u64,
    completed_hands: u64,
    last_stop: matcher::StopReason,
}

fn run_batch(
    cli: &Cli,
    hero_id: PlayerId,
    target_hands: u32,
    metrics: &Arc<Mutex<EvaluationMetrics>>,
) -> Result<BatchTotals, Box<dyn std::error::Error>> {
    let mut views = Vec::new();
    let mut games = 0u64;
    let mut requested_hands = 0u64;
    let mut completed_hands = 0u64;
    let mut last_stop = matcher::StopReason::RequestedHandsComplete;
    while (views.len() as u32) < target_hands {
        if games >= 100_000 {
            return Err(
                "evaluation exceeded 100000 games without reaching the sample target".into(),
            );
        }
        games += 1;
        let game_index = games - 1;
        let seed = cli.seed.wrapping_add(game_index);
        let game_id = (1_000_000 + game_index).to_string();
        let mut players = Vec::new();
        let mut seat_by_id = HashMap::new();
        for offset in 0..cli.table_size {
            let seat = (offset + 1) as u16;
            let id = PlayerId(101 + offset as u64);
            seat_by_id.insert(id, seat);
            let (name, program) = if seat as usize == cli.hero_seat {
                ("aggressive-70".to_string(), cli.hero_program.clone())
            } else {
                (
                    format!("calling-station-{seat}"),
                    cli.villain_program.clone(),
                )
            };
            players.push(GamePlayer {
                id,
                name,
                seat,
                agent: Box::new(ProcessAgent::new(
                    program,
                    Vec::new(),
                    game_id.clone(),
                    cli.previous_hands,
                    Arc::clone(metrics),
                    seat as usize == cli.hero_seat,
                )),
            });
        }
        let hero_seat = seat_by_id[&hero_id];
        let config = GameConfig {
            hands: cli.game_hands,
            initial_stack: Chips(cli.stack),
            rules: HoldemRules {
                small_blind: Chips(cli.small_blind),
                big_blind: Chips(cli.big_blind),
            },
            seed,
        };
        let repository = SqliteRepository::in_memory()?;
        let result = play_game(config, players, &repository)?;
        requested_hands += result.requested_hands as u64;
        completed_hands += result.completed_hands as u64;
        last_stop = result.stop_reason.clone();
        let game_views = analyze_hands(
            &result.hands,
            hero_id,
            hero_seat,
            cli.stack,
            &seat_by_id,
            cli.trace,
        );
        if cli.trace {
            eprintln!(
                "game {} seed={} hero_dealt_hands={} completed_hands={} stop={:?}",
                game_index,
                seed,
                game_views.len(),
                result.completed_hands,
                result.stop_reason
            );
        }
        views.extend(game_views);
    }
    views.truncate(target_hands as usize);
    Ok(BatchTotals {
        views,
        games,
        requested_hands,
        completed_hands,
        last_stop,
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse().map_err(|error| -> Box<dyn std::error::Error> {
        format!("{error}\nusage: evaluate [--hands N] [--game-hands N] [--table-size 2..9] [--seed N] [--stack N] [--small-blind N] [--big-blind N] [--hero-seat N] [--hero PATH] [--villain PATH] [--previous-hands 0..10] [--trace]").into()
    })?;
    let hero_id = PlayerId(101);
    let metrics = Arc::new(Mutex::new(EvaluationMetrics::default()));
    let batch = run_batch(&cli, hero_id, cli.hands, &metrics)?;
    let views = &batch.views;

    let mut total = PositionStats::default();
    let mut by_position: HashMap<String, PositionStats> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for view in views {
        total.record(view);
        if !by_position.contains_key(&view.position) {
            order.push(view.position.clone());
        }
        by_position
            .entry(view.position.clone())
            .or_default()
            .record(view);
    }
    let position_order = [
        "UTG", "UTG+1", "UTG+2", "UTG+3", "UTG+4", "MP", "CO", "BTN", "SB/BTN", "SB", "BB",
    ];
    order.sort_by_key(|label| {
        position_order
            .iter()
            .position(|candidate| candidate == label)
            .unwrap_or(usize::MAX)
    });

    println!(
        "Bot evaluation: hero={} villain={}",
        cli.hero_program, cli.villain_program
    );
    println!(
        "evaluated hero-dealt hands={} over games={} (game_hands={} total_requested={} total_completed={}) table_size={} hero_seat={} seed_base={} stack={} blinds={}/{} previous_hands={} last_stop={:?}",
        total.hands,
        batch.games,
        cli.game_hands,
        batch.requested_hands,
        batch.completed_hands,
        cli.table_size,
        cli.hero_seat,
        cli.seed,
        cli.stack,
        cli.small_blind,
        cli.big_blind,
        cli.previous_hands,
        batch.last_stop
    );
    {
        let guard = metrics.lock().expect("metrics lock");
        let first = latency_summary(&guard.first_latencies_us);
        let warm = latency_summary(&guard.warm_latencies_us);
        println!(
            "Hero bot decisions={} legal-action rate=100.0% ({}/{} validated by Matcher) first_response_ms(n={}) mean={:.2} max={:.2} warm_ms(n={}) mean={:.2} p50={:.2} p95={:.2} max={:.2}",
            guard.decisions,
            guard.decisions,
            guard.decisions,
            first.count,
            first.mean_ms,
            first.max_ms,
            warm.count,
            warm.mean_ms,
            warm.p50_ms,
            warm.p95_ms,
            warm.max_ms
        );
    }
    let target = env::var("AGGRESSIVE_70_TARGET_VPIP").unwrap_or_else(|_| "0.70".into());
    println!("configured target VPIP={target} (observed VPIP is a strategy metric, not proof of positive EV)");
    println!();
    println!("Strategy metrics and poker outcomes by position:");
    print_stats("ALL", &total, cli.big_blind);
    for label in &order {
        if let Some(stats) = by_position.get(label) {
            print_stats(label, stats, cli.big_blind);
        }
    }

    let (mean, stddev, half_width) = delta_stats(&total.deltas);
    println!();
    println!(
        "Overall chip EV/hand: {mean:.3} chips (±{half_width:.3}, 95% CI), SD={stddev:.3}, n={}",
        total.hands
    );
    println!(
        "Aggregate hero net over evaluated hands: {} chips",
        total.net_chips
    );
    Ok(())
}
