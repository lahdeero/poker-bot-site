use axum::{extract::{State, ws::{Message, WebSocket, WebSocketUpgrade}}, response::IntoResponse, routing::get, Router};
use poker_core::{Action, Card, Chips, Event, Game, HoldemRules, LegalActions, Player, PlayerId, PublicView, Rank, Suit};
use futures_util::StreamExt;
use matcher::{hand_context_json, play_game, previous_hand_json, public_action_json, public_actions_from_events, public_hand_json, revealed_hole_cards, AgentError, GameConfig, GamePlayer, HandContext, HandControl, HandSummary, MatchRepository, PlayerAgent, PlayerObservation, SqliteRepository, StopReason, MAX_PREVIOUS_HANDS};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::{hash_map::{DefaultHasher, HashMap}, HashSet}, env, hash::{Hash, Hasher}, io::{BufRead, BufReader, Write}, process::{Child, ChildStdin, ChildStderr, ChildStdout, Command, Stdio}, sync::{Arc, Condvar, Mutex, atomic::{AtomicU64, Ordering}, mpsc}, thread, time::Duration};
use tokio::sync::{broadcast, mpsc as tokio_mpsc};
use uuid::Uuid;

const MAX_LIMIT: u32 = 100;
const UNLIMITED_PLAY_HANDS: u32 = u32::MAX;
const MAX_RESPONSE_BYTES: usize = 65_536;
const MAX_STDERR_LINE_BYTES: usize = 512;
const MAX_STDERR_LOG_BYTES: usize = 8_192;
const DEFAULT_DECISION_TIMEOUT_MS: u64 = 10_000;
const DEFAULT_STARTUP_TIMEOUT_MS: u64 = 15_000;
const MAX_TIMEOUT_MS: u64 = 3_600_000;
const DEFAULT_PREVIOUS_HANDS: usize = 0;
#[derive(Clone, Deserialize, Debug)]
struct BotSpec { id: String, name: String, player_id: u64, program: String, #[serde(default)] args: Vec<String>, #[serde(default)] description: String }
#[derive(Clone, Copy, Debug)]
struct BotRuntimeConfig { decision_timeout: Duration, startup_timeout: Duration, previous_hands: usize }
#[derive(Clone)]
struct AppState { db_path: String, bots: Arc<Vec<BotSpec>>, events: broadcast::Sender<Value>, bot_config: BotRuntimeConfig, play_sessions: Arc<Mutex<HashMap<String, Arc<PlaySession>>>> }
#[derive(Clone)]
struct PlayPlayerInfo { player_id: PlayerId, name: String, seat: u16, is_human: bool }

enum HumanOutcome { Act(Action), Leave }

struct PendingTurn { request_id: String, legal_actions: LegalActions, current_bet: Chips, max_total: Chips }

struct PlayShared {
    latest_state: Value,
    pending: Option<PendingTurn>,
    last_request_id: Option<String>,
    leaving: bool,
    at_boundary: bool,
    continue_requested: bool,
    ended: bool,
    subscribers: HashMap<u64, tokio_mpsc::UnboundedSender<Value>>,
    next_subscriber_id: u64,
}

struct PlaySession {
    game_id: i64,
    match_id: i64,
    token: String,
    human_player_id: PlayerId,
    requested_hands: u32,
    players: Vec<PlayPlayerInfo>,
    shared: Mutex<PlayShared>,
    gate: Condvar,
    action_tx: mpsc::Sender<HumanOutcome>,
}

impl PlaySession {
    fn latest_state(&self) -> Value {
        self.shared.lock().unwrap().latest_state.clone()
    }

    fn name_of(&self, player_id: PlayerId) -> String {
        self.players.iter().find(|player| player.player_id == player_id).map(|player| player.name.clone()).unwrap_or_else(|| format!("Player {}", player_id.0))
    }

    fn broadcast_state(&self, state: &Value) {
        let message = json!({"protocol_version":1,"type":"play.updated","game_id":self.game_id.to_string(),"state":state});
        let mut shared = self.shared.lock().unwrap();
        shared.subscribers.retain(|_, sender| sender.send(message.clone()).is_ok());
    }

    fn publish_state(&self, state: Value) {
        { self.shared.lock().unwrap().latest_state = state.clone(); }
        self.broadcast_state(&state);
    }

    fn register_subscriber(&self, sender: tokio_mpsc::UnboundedSender<Value>) -> u64 {
        let mut shared = self.shared.lock().unwrap();
        shared.next_subscriber_id += 1;
        let id = shared.next_subscriber_id;
        shared.subscribers.insert(id, sender);
        id
    }

    fn unregister_subscriber(&self, id: u64) {
        self.shared.lock().unwrap().subscribers.remove(&id);
    }

    fn is_leaving(&self) -> bool {
        self.shared.lock().unwrap().leaving
    }

    fn wait_before_hand(&self) -> HandControl {
        let mut shared = self.shared.lock().unwrap();
        loop {
            if shared.leaving {
                return HandControl::Leave;
            }
            if shared.continue_requested {
                shared.continue_requested = false;
                shared.at_boundary = false;
                return HandControl::Continue;
            }
            shared = self.gate.wait(shared).unwrap();
        }
    }

    fn finish(&self, status: &str, failure: Option<&str>) {
        let state = {
            let mut shared = self.shared.lock().unwrap();
            shared.ended = true;
            shared.leaving = true;
            shared.at_boundary = false;
            shared.continue_requested = false;
            shared.pending = None;
            let mut state = shared.latest_state.clone();
            state["status"] = json!(status);
            state["pending_next_hand"] = json!(false);
            state["turn"] = Value::Null;
            if let Some(failure) = failure {
                state["failure"] = json!(failure);
            } else if let Some(object) = state.as_object_mut() {
                object.remove("failure");
            }
            shared.latest_state = state.clone();
            self.gate.notify_all();
            state
        };
        self.broadcast_state(&state);
    }
}

fn card_list(cards: &[Card]) -> Vec<String> { cards.iter().copied().map(card_code).collect() }

fn starting_stacks_json(players: &[PlayPlayerInfo], stack: &Chips) -> Vec<Value> {
    let mut sorted = players.to_vec();
    sorted.sort_by_key(|player| player.seat);
    sorted.into_iter().map(|player| json!({
        "player_id": player.player_id.0.to_string(),
        "seat": player.seat,
        "stack": stack.0.to_string(),
    })).collect()
}

fn play_initial_snapshot(game_id: i64, match_id: i64, human_player_id: PlayerId, players: &[PlayPlayerInfo], config: &GameConfig) -> Value {
    let mut sorted = players.to_vec();
    sorted.sort_by_key(|player| player.seat);
    json!({
        "game_id": game_id.to_string(),
        "match_id": match_id.to_string(),
        "status": "queued",
        "human_player_id": human_player_id.0.to_string(),
        "hand_number": "0",
        "hand_id": "0",
        "button_player_id": "",
        "actor_player_id": Value::Null,
        "small_blind": config.rules.small_blind.0.to_string(),
        "big_blind": config.rules.big_blind.0.to_string(),
        "street": "preflop",
        "board": [],
        "pot": "0",
        "players": sorted.iter().map(|player| json!({
            "player_id": player.player_id.0.to_string(),
            "name": player.name,
            "seat": player.seat,
            "stack": config.initial_stack.0.to_string(),
            "street_contribution": "0",
            "total_contribution": "0",
            "folded": false,
            "all_in": false,
            "is_human": player.is_human,
        })).collect::<Vec<_>>(),
        "starting_stacks": starting_stacks_json(players, &config.initial_stack),
        "actions": [],
        "hero": {
            "player_id": human_player_id.0.to_string(),
            "hole_cards": [],
        },
        "turn": Value::Null,
        "result": Value::Null,
        "pending_next_hand": false,
    })
}

fn legal_actions_json(legal: &LegalActions) -> Value {
    json!({
        "to_call": legal.to_call.0.to_string(),
        "can_fold": legal.can_fold,
        "can_check": legal.can_check,
        "can_call": legal.can_call,
        "min_raise_to": legal.min_raise_to.map(|value| value.0.to_string()),
        "max_raise_to": legal.max_raise_to.map(|value| value.0.to_string()),
    })
}

fn play_active_snapshot(session: &PlaySession, hand: &HandContext, view: &PublicView, turn: Option<Value>, status: &str) -> Value {
    let mut view_players = view.players.clone();
    view_players.sort_by_key(|player| player.seat);
    let hero_cards = view_players.iter().find(|player| player.id == session.human_player_id).and_then(|player| player.hole_cards).map(|cards| cards.iter().copied().map(card_code).collect::<Vec<_>>()).unwrap_or_default();
    let players = view_players.iter().map(|player| json!({
        "player_id": player.id.0.to_string(),
        "name": session.name_of(player.id),
        "seat": player.seat,
        "stack": player.stack.0.to_string(),
        "street_contribution": player.street_contribution.0.to_string(),
        "total_contribution": player.total_contribution.0.to_string(),
        "folded": player.folded,
        "all_in": player.all_in,
        "is_human": player.id == session.human_player_id,
    })).collect::<Vec<_>>();
    let actions = hand.actions.iter().map(public_action_json).collect::<Vec<_>>();
    let starting = hand.starting_stacks.iter().map(|stack| json!({
        "player_id": stack.player_id.0.to_string(),
        "seat": stack.seat,
        "stack": stack.stack.0.to_string(),
    })).collect::<Vec<_>>();
    json!({
        "game_id": session.game_id.to_string(),
        "match_id": session.match_id.to_string(),
        "status": status,
        "human_player_id": session.human_player_id.0.to_string(),
        "hand_number": hand.hand_number.to_string(),
        "hand_id": hand.hand_id.0.to_string(),
        "button_player_id": hand.button_player_id.0.to_string(),
        "actor_player_id": view.actor.map(|id| id.0.to_string()),
        "small_blind": hand.small_blind.0.to_string(),
        "big_blind": hand.big_blind.0.to_string(),
        "street": format!("{:?}", view.street).to_lowercase(),
        "board": card_list(&view.board),
        "pot": view.pot.0.to_string(),
        "players": players,
        "starting_stacks": starting,
        "actions": actions,
        "hero": {
            "player_id": session.human_player_id.0.to_string(),
            "hole_cards": hero_cards,
        },
        "turn": turn.unwrap_or(Value::Null),
        "result": Value::Null,
        "pending_next_hand": false,
    })
}

fn final_board_cards(events: &[Event]) -> Vec<Card> {
    events.iter().rev().find_map(|event| match event { Event::BoardDealt { cards } => Some(cards.clone()), _ => None }).unwrap_or_default()
}

fn play_result_snapshot(session: &PlaySession, previous: &Value, hand: &HandSummary, final_players: &[Player], pending_next_hand: bool) -> Value {
    let mut state = previous.clone();
    let board = final_board_cards(&hand.events);
    let folded = hand.events.iter().filter_map(|event| match event {
        Event::ActionTaken { player, action: Action::Fold, .. } | Event::PlayerFolded { player } => Some(*player),
        _ => None,
    }).collect::<HashSet<_>>();
    let all_in = hand.events.iter().filter_map(|event| match event {
        Event::ActionTaken { player, action: Action::AllIn, .. } | Event::PlayerAllIn { player } => Some(*player),
        _ => None,
    }).collect::<HashSet<_>>();
    let mut sorted_players = session.players.clone();
    sorted_players.sort_by_key(|player| player.seat);
    let players = sorted_players.iter().map(|player| {
        let stack = final_players.iter().find(|entry| entry.id == player.player_id).map(|entry| entry.stack.0).unwrap_or(0);
        json!({
            "player_id": player.player_id.0.to_string(),
            "name": player.name,
            "seat": player.seat,
            "stack": stack.to_string(),
            "street_contribution": "0",
            "total_contribution": "0",
            "folded": folded.contains(&player.player_id),
            "all_in": all_in.contains(&player.player_id) || (stack == 0 && !folded.contains(&player.player_id)),
            "is_human": player.is_human,
        })
    }).collect::<Vec<_>>();
    let awards = hand.result.awards.iter().map(|award| json!({
        "amount": award.amount.0.to_string(),
        "winners": award.winners.iter().map(|id| id.0.to_string()).collect::<Vec<_>>(),
    })).collect::<Vec<_>>();
    let winners = hand.result.awards.iter().flat_map(|award| award.winners.iter().map(|id| id.0.to_string())).collect::<Vec<_>>();
    let mut unique_winners = Vec::new();
    for winner in winners { if !unique_winners.contains(&winner) { unique_winners.push(winner); } }
    let reveal_all = !hand.result.ranks.is_empty() || !all_in.is_empty();
    let hole_cards = hand.hole_cards.iter().filter(|(player_id, _)| reveal_all || *player_id == session.human_player_id).map(|(player_id, cards)| json!({
        "player_id": player_id.0.to_string(),
        "cards": cards.iter().copied().map(card_code).collect::<Vec<_>>(),
    })).collect::<Vec<_>>();
    let pot: u64 = hand.result.awards.iter().map(|award| award.amount.0).sum();
    let result = json!({
        "hand_number": hand.number.to_string(),
        "hand_id": hand.id.0.to_string(),
        "uuid": hand.uuid,
        "awards": awards,
        "winners": unique_winners,
        "board": card_list(&board),
        "hole_cards": hole_cards,
        "final_stacks": sorted_players.iter().map(|player| {
            let stack = final_players.iter().find(|entry| entry.id == player.player_id).map(|entry| entry.stack.0).unwrap_or(0);
            json!({"player_id": player.player_id.0.to_string(), "seat": player.seat, "stack": stack.to_string()})
        }).collect::<Vec<_>>(),
    });
    let actions = public_actions_from_events(&hand.events).iter().map(public_action_json).collect::<Vec<_>>();
    state["status"] = json!("running");
    state["hand_number"] = json!(hand.number.to_string());
    state["hand_id"] = json!(hand.id.0.to_string());
    state["button_player_id"] = json!(hand.button.0.to_string());
    state["actor_player_id"] = Value::Null;
    state["street"] = json!("result");
    state["board"] = json!(card_list(&board));
    state["pot"] = json!(pot.to_string());
    state["players"] = json!(players);
    state["actions"] = json!(actions);
    state["turn"] = Value::Null;
    state["result"] = result;
    state["pending_next_hand"] = json!(pending_next_hand);
    state
}

fn parse_action_value(action: &Value) -> Result<Action, AgentError> {
    let kind = action.get("kind").and_then(Value::as_str).ok_or_else(|| AgentError("missing action kind".into()))?;
    let total = || action.get("total").and_then(Value::as_str).and_then(|value| value.parse::<u64>().ok()).map(Chips).ok_or_else(|| AgentError("action total must be a decimal string".into()));
    match kind {
        "fold" => Ok(Action::Fold),
        "check" => Ok(Action::Check),
        "call" => Ok(Action::Call),
        "all_in" => Ok(Action::AllIn),
        "bet" => Ok(Action::Bet { total: total()? }),
        "raise_to" => Ok(Action::RaiseTo { total: total()? }),
        _ => Err(AgentError("unknown action kind".into())),
    }
}

fn validate_play_action(action: Action, legal: &LegalActions, current_bet: Chips, max_total: Chips) -> Result<(), String> {
    match action {
        Action::Fold => if legal.can_fold { Ok(()) } else { Err("Fold is not legal right now.".into()) },
        Action::Check => if legal.can_check { Ok(()) } else { Err("Check is not legal right now.".into()) },
        Action::Call => if legal.can_call { Ok(()) } else { Err("Call is not legal right now.".into()) },
        Action::AllIn => {
            if max_total.0 == 0 { return Err("All-in is not legal right now.".into()); }
            if max_total.0 > current_bet.0 {
                match legal.max_raise_to { Some(max) if max.0 == max_total.0 => Ok(()), _ => Err("All-in is not legal right now.".into()) }
            } else if legal.can_call { Ok(()) } else { Err("All-in is not legal right now.".into()) }
        }
        Action::Bet { total } => {
            if current_bet.0 != 0 { return Err("Use raise_to when there is already a bet on this street.".into()); }
            let min = legal.min_raise_to.ok_or_else(|| "Bet is not legal right now.".to_string())?;
            let max = legal.max_raise_to.ok_or_else(|| "Bet is not legal right now.".to_string())?;
            if total.0 < min.0 || total.0 > max.0 { Err(format!("Bet total must be between {} and {}.", min.0, max.0)) } else { Ok(()) }
        }
        Action::RaiseTo { total } => {
            if current_bet.0 == 0 { return Err("Use bet when there is no bet on this street.".into()); }
            let min = legal.min_raise_to.ok_or_else(|| "Raise is not legal right now.".to_string())?;
            let max = legal.max_raise_to.ok_or_else(|| "Raise is not legal right now.".to_string())?;
            if total.0 <= current_bet.0 || total.0 < min.0 || total.0 > max.0 { Err(format!("Raise total must be between {} and {}.", min.0, max.0)) } else { Ok(()) }
        }
    }
}

fn parse_play_action_value(action: &Value, legal: &LegalActions, current_bet: Chips, max_total: Chips) -> Result<Action, String> {
    let parsed = parse_action_value(action).map_err(|error| error.0)?;
    validate_play_action(parsed, legal, current_bet, max_total)?;
    Ok(parsed)
}

struct HumanAgent {
    session: Arc<PlaySession>,
    receiver: mpsc::Receiver<HumanOutcome>,
    leave_requested: bool,
    turn: u64,
}

impl PlayerAgent for HumanAgent {
    fn choose_action(&mut self, observation: &PlayerObservation) -> Result<Action, AgentError> {
        self.turn += 1;
        let request_id = format!("play-{}-hand-{}-turn-{}", self.session.game_id, observation.hand.hand_number, self.turn);
        let current_bet = observation.view.players.iter().map(|player| player.street_contribution.0).max().unwrap_or(0);
        let max_total = observation.view.players.iter().find(|player| player.id == observation.player_id).map(|player| player.street_contribution.0 + player.stack.0).unwrap_or(0);
        let leaving = {
            let mut shared = self.session.shared.lock().unwrap();
            if shared.leaving {
                true
            } else {
                shared.pending = Some(PendingTurn {
                    request_id: request_id.clone(),
                    legal_actions: observation.legal_actions.clone(),
                    current_bet: Chips(current_bet),
                    max_total: Chips(max_total),
                });
                false
            }
        };
        if leaving {
            self.leave_requested = true;
            return Ok(Action::Fold);
        }
        let turn = json!({"request_id": request_id, "legal_actions": legal_actions_json(&observation.legal_actions)});
        let snapshot = play_active_snapshot(&self.session, &observation.hand, &observation.view, Some(turn), "running");
        self.session.publish_state(snapshot);
        match self.receiver.recv() {
            Ok(HumanOutcome::Act(action)) => Ok(action),
            Ok(HumanOutcome::Leave) => {
                self.leave_requested = true;
                Ok(Action::Fold)
            }
            Err(_) => Err(AgentError("play session closed".into())),
        }
    }

    fn take_leave_request(&mut self) -> bool {
        std::mem::take(&mut self.leave_requested)
    }
}

#[derive(Clone)]
struct ReservedPlayer { player_id: u64, name: String, is_human: bool }

fn play_session_for_payload(state: &AppState, payload: &Value) -> Result<Arc<PlaySession>, (&'static str, String)> {
    let game_id = payload.get("game_id").and_then(Value::as_str).ok_or(("invalid_request", "game_id must be a decimal string.".into()))?;
    if game_id.is_empty() || !game_id.chars().all(|character| character.is_ascii_digit()) {
        return Err(("invalid_request", "game_id must be a decimal string.".into()));
    }
    let token = payload.get("token").and_then(Value::as_str).filter(|value| !value.is_empty()).ok_or(("forbidden", "A valid play session token is required.".into()))?;
    let session = state.play_sessions.lock().unwrap().get(game_id).cloned().ok_or(("not_found", "Play session not found.".into()))?;
    if session.token != token { return Err(("forbidden", "Invalid play session token.".into())); }
    Ok(session)
}

fn play_subscribe(state: &AppState, payload: &Value, sender: &tokio_mpsc::UnboundedSender<Value>, subscriptions: &mut HashMap<String, u64>) -> Result<Value, (&'static str, String)> {
    let session = play_session_for_payload(state, payload)?;
    let game_id = session.game_id.to_string();
    if let Some(previous) = subscriptions.remove(&game_id) { session.unregister_subscriber(previous); }
    let id = session.register_subscriber(sender.clone());
    subscriptions.insert(game_id, id);
    Ok(json!({"state": session.latest_state()}))
}

fn play_unsubscribe(state: &AppState, payload: &Value, subscriptions: &mut HashMap<String, u64>) -> Result<Value, (&'static str, String)> {
    let game_id = payload.get("game_id").and_then(Value::as_str).ok_or(("invalid_request", "game_id must be a decimal string.".into()))?;
    if let Some(id) = subscriptions.remove(game_id) {
        if let Some(session) = state.play_sessions.lock().unwrap().get(game_id).cloned() { session.unregister_subscriber(id); }
    }
    Ok(json!({"unsubscribed": true}))
}

fn play_act(state: &AppState, payload: &Value) -> Result<Value, (&'static str, String)> {
    let session = play_session_for_payload(state, payload)?;
    let request_id = payload.get("request_id").and_then(Value::as_str).ok_or(("invalid_request", "request_id is required.".into()))?;
    let action_value = payload.get("action").ok_or(("invalid_request", "action is required.".into()))?;
    let action = {
        let mut shared = session.shared.lock().unwrap();
        if shared.ended { return Err(("session_ended", "Play session has ended.".into())); }
        if shared.leaving { return Err(("session_ended", "Play session is leaving the table.".into())); }
        let Some(pending) = shared.pending.as_ref() else {
            if shared.last_request_id.as_deref() == Some(request_id) { return Err(("stale_turn", "This turn is no longer active.".into())); }
            return Err(("no_pending_turn", "There is no pending turn for the human player.".into()));
        };
        if pending.request_id != request_id { return Err(("stale_turn", "This turn is no longer active.".into())); }
        let action = parse_play_action_value(action_value, &pending.legal_actions, pending.current_bet, pending.max_total).map_err(|message| ("invalid_action", message))?;
        let resolved = pending.request_id.clone();
        shared.pending = None;
        shared.last_request_id = Some(resolved);
        action
    };
    session.action_tx.send(HumanOutcome::Act(action)).map_err(|_| ("session_ended", "Play session is no longer running.".into()))?;
    Ok(json!({"accepted": true}))
}

fn play_continue(state: &AppState, payload: &Value) -> Result<Value, (&'static str, String)> {
    let session = play_session_for_payload(state, payload)?;
    let mut shared = session.shared.lock().unwrap();
    if shared.ended { return Err(("session_ended", "Play session has ended.".into())); }
    if shared.leaving { return Err(("session_ended", "Play session is leaving the table.".into())); }
    if !shared.at_boundary { return Err(("not_at_boundary", "No hand is waiting to continue.".into())); }
    shared.continue_requested = true;
    session.gate.notify_all();
    Ok(json!({"accepted": true}))
}

fn play_leave(state: &AppState, payload: &Value) -> Result<Value, (&'static str, String)> {
    let session = play_session_for_payload(state, payload)?;
    let send_leave = {
        let mut shared = session.shared.lock().unwrap();
        if shared.ended { return Ok(json!({"accepted": true})); }
        shared.leaving = true;
        shared.continue_requested = false;
        shared.at_boundary = false;
        let pending = shared.pending.take();
        if let Some(pending) = &pending { shared.last_request_id = Some(pending.request_id.clone()); }
        session.gate.notify_all();
        pending.is_some()
    };
    if send_leave { let _ = session.action_tx.send(HumanOutcome::Leave); }
    Ok(json!({"accepted": true}))
}

fn resolve_play_config(state: &AppState, payload: &Value) -> Result<(Vec<BotSpec>, GameConfig), (&'static str, String)> {
    let ids = payload.get("bot_ids").and_then(Value::as_array).ok_or(("invalid_request", "bot_ids must be an array.".into()))?;
    if ids.is_empty() { return Err(("invalid_request", "Choose at least one bot opponent.".into())); }
    if ids.len() > 5 { return Err(("invalid_request", "A play table supports one human and up to five bots.".into())); }
    let mut selected = Vec::new();
    let mut unique = HashSet::new();
    for id in ids {
        let id = id.as_str().ok_or(("invalid_request", "Bot IDs must be strings.".into()))?;
        if !unique.insert(id) { return Err(("invalid_request", "Bot IDs must be unique.".into())); }
        selected.push(state.bots.iter().find(|bot| bot.id == id).cloned().ok_or(("unknown_bot", format!("Bot '{id}' is not registered.")))?);
    }
    let duplicate_player_id = selected.iter().map(|bot| bot.player_id).collect::<HashSet<_>>().len() != selected.len();
    if duplicate_player_id { return Err(("invalid_registry", "Registered bot player IDs must be unique.".into())); }
    let initial = match payload.get("initial_stack") {
        None | Some(Value::Null) => 200,
        Some(_) => decimal(payload, "initial_stack")?,
    };
    let small = match payload.get("small_blind") {
        None | Some(Value::Null) => 1,
        Some(_) => decimal(payload, "small_blind")?,
    };
    let big = match payload.get("big_blind") {
        None | Some(Value::Null) => 2,
        Some(_) => decimal(payload, "big_blind")?,
    };
    if initial == 0 || small == 0 || big < small {
        return Err(("invalid_request", "Stack and blinds must be positive, and big blind must be at least the small blind.".into()));
    }
    let seed = match payload.get("seed") {
        None | Some(Value::Null) => (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64).max(1),
        Some(Value::String(raw)) => raw.parse::<u64>().map_err(|_| ("invalid_request", "seed must be an unsigned decimal string.".into()))?,
        Some(_) => return Err(("invalid_request", "seed must be an unsigned decimal string.".into())),
    };
    if initial > i64::MAX as u64 || small > i64::MAX as u64 || big > i64::MAX as u64 || seed > i64::MAX as u64 || selected.iter().any(|bot| bot.player_id > i64::MAX as u64) {
        return Err(("invalid_request", "IDs, seed, blinds, and stack must fit SQLite's signed 64-bit storage.".into()));
    }
    let config = GameConfig { hands: UNLIMITED_PLAY_HANDS, initial_stack: Chips(initial), rules: HoldemRules { small_blind: Chips(small), big_blind: Chips(big) }, seed };
    Ok((selected, config))
}

fn allocate_human_player_id(path: &str, reserved: &[u64]) -> Result<u64, (&'static str, String)> {
    let connection = open(path)?;
    let reserved_set = reserved.iter().copied().collect::<HashSet<_>>();
    let mut candidate = 1_000_001u64;
    while candidate <= i64::MAX as u64 {
        if !reserved_set.contains(&candidate) {
            let exists: Option<i64> = connection.query_row("SELECT id FROM players WHERE id=?1", [candidate as i64], |row| row.get(0)).optional().map_err(|_| ("storage_error", "Could not allocate a human player.".into()))?;
            if exists.is_none() { return Ok(candidate); }
        }
        candidate += 1;
    }
    Err(("storage_error", "Could not allocate a human player.".into()))
}

fn create_play(state: &AppState, payload: &Value) -> Result<Value, (&'static str, String)> {
    let (selected, config) = resolve_play_config(state, payload)?;
    let mut reserved_ids = state.bots.iter().map(|bot| bot.player_id).collect::<Vec<_>>();
    reserved_ids.extend(selected.iter().map(|bot| bot.player_id));
    let human_player_id = PlayerId(allocate_human_player_id(&state.db_path, &reserved_ids)?);
    let match_id = create_single_game_match(&state.db_path)?;
    let mut reserved_players = vec![ReservedPlayer { player_id: human_player_id.0, name: "You".into(), is_human: true }];
    let mut players_info = vec![PlayPlayerInfo { player_id: human_player_id, name: "You".into(), seat: 0, is_human: true }];
    for (index, bot) in selected.iter().enumerate() {
        let seat = (index + 1) as u16;
        reserved_players.push(ReservedPlayer { player_id: bot.player_id, name: bot.name.clone(), is_human: false });
        players_info.push(PlayPlayerInfo { player_id: PlayerId(bot.player_id), name: bot.name.clone(), seat, is_human: false });
    }
    let reservation = reserve_game(&state.db_path, &config, &reserved_players, match_id)?;
    let game_id = reservation.to_string();
    let play_id = Uuid::new_v4().to_string();
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let (action_tx, action_rx) = mpsc::channel();
    let initial_state = play_initial_snapshot(reservation, match_id, human_player_id, &players_info, &config);
    let session = Arc::new(PlaySession {
        game_id: reservation,
        match_id,
        token: token.clone(),
        human_player_id,
        requested_hands: config.hands,
        players: players_info,
        shared: Mutex::new(PlayShared {
            latest_state: initial_state,
            pending: None,
            last_request_id: None,
            leaving: false,
            at_boundary: false,
            continue_requested: false,
            ended: false,
            subscribers: HashMap::new(),
            next_subscriber_id: 0,
        }),
        gate: Condvar::new(),
        action_tx,
    });
    state.play_sessions.lock().unwrap().insert(game_id.clone(), session.clone());
    let id_cell = Arc::new(AtomicU64::new(reservation as u64));
    let events = state.events.clone();
    let bot_config = state.bot_config;
    let mut game_players = vec![GamePlayer { id: human_player_id, name: "You".into(), seat: 0, agent: Box::new(HumanAgent { session: session.clone(), receiver: action_rx, leave_requested: false, turn: 0 }) }];
    for (index, bot) in selected.into_iter().enumerate() {
        game_players.push(GamePlayer { id: PlayerId(bot.player_id), name: bot.name.clone(), seat: (index + 1) as u16, agent: Box::new(ProcessAgent::new(bot, id_cell.clone(), events.clone(), bot_config)) });
    }
    let db = state.db_path.clone();
    let worker_game_id = game_id.clone();
    let worker_session = session.clone();
    std::thread::spawn(move || {
        let game_id = worker_game_id;
        let repository = match SqliteRepository::open(&db) {
            Ok(repo) => repo,
            Err(error) => {
                eprintln!("admin-bff: cannot open matcher store for play game {reservation}: {error}");
                let failure = "Game storage could not be opened.";
                if let Ok(connection) = Connection::open(&db) {
                    let _ = connection.execute("UPDATE games SET status='failed',finished_at=unixepoch(),failure_message=?1 WHERE id=?2", params![failure, reservation]);
                    let _ = connection.execute("UPDATE matches SET status='failed',finished_at=unixepoch() WHERE id=(SELECT match_id FROM games WHERE id=?1) AND (SELECT COUNT(*) FROM games WHERE match_id=matches.id)=requested_games AND NOT EXISTS(SELECT 1 FROM games WHERE match_id=matches.id AND status IN ('queued','running'))", [reservation]);
                }
                worker_session.finish("failed", Some(failure));
                let _ = events.send(json!({"protocol_version":1,"type":"game.updated","game_id":game_id,"status":"failed","failure":failure}));
                let _ = events.send(json!({"protocol_version":1,"type":"games.changed","game_id":game_id}));
                return;
            }
        };
        let observer = BroadcastRepository { inner: repository, events: events.clone(), game_id: reservation, db_path: db.clone(), play: Some(worker_session.clone()) };
        if let Err(error) = play_game(config, game_players, &observer) {
            eprintln!("admin-bff: play game {reservation} failed: {error}");
            let failure = "Game execution failed. Check the BFF server log for details.";
            if let Ok(connection) = Connection::open(&db) {
                let _ = connection.execute("UPDATE games SET status='failed',finished_at=unixepoch(),failure_message=?1 WHERE id=?2", params![failure, reservation]);
                let _ = connection.execute("UPDATE matches SET status='failed',finished_at=unixepoch() WHERE id=(SELECT match_id FROM games WHERE id=?1) AND (SELECT COUNT(*) FROM games WHERE match_id=matches.id)=requested_games AND NOT EXISTS(SELECT 1 FROM games WHERE match_id=matches.id AND status IN ('queued','running'))", [reservation]);
            }
            worker_session.finish("failed", Some(failure));
            let _ = events.send(json!({"protocol_version":1,"type":"game.updated","game_id":game_id,"status":"failed","failure":failure}));
            let _ = events.send(json!({"protocol_version":1,"type":"games.changed","game_id":game_id}));
        }
    });
    let _ = state.events.send(json!({"protocol_version":1,"type":"games.changed","game_id":game_id}));
    Ok(json!({"accepted":true,"game_id":game_id,"match_id":match_id.to_string(),"play_id":play_id,"player_id":human_player_id.0.to_string(),"token":token}))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let db_path = env::var("ADMIN_DB").unwrap_or_else(|_| "poker.sqlite".into());
    let _repository = SqliteRepository::open(&db_path)?;
    ensure_tournament_schema(&db_path)?;
    recover_interrupted_tournaments(&db_path)?;
    backfill_legacy_matches(&db_path)?;
    let bots: Vec<BotSpec> = env::var("ADMIN_BOT_REGISTRY").ok().map(|value| serde_json::from_str(&value)).transpose()?.unwrap_or_default();
    let bot_config = bot_runtime_config_from_env()?;
    let (events, _) = broadcast::channel(256);
    let state = AppState { db_path, bots: Arc::new(bots), events, bot_config, play_sessions: Arc::new(Mutex::new(HashMap::new())) };
    let app = Router::new().route("/ws", get(ws_handler)).with_state(state);
    let address = env::var("ADMIN_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let listener = tokio::net::TcpListener::bind(&address).await?;
    eprintln!("admin-bff listening on ws://{address}/ws");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(mut socket: WebSocket, state: AppState) {
    let mut subscribed = HashSet::<String>::new();
    let mut receiver = state.events.subscribe();
    let (play_tx, mut play_rx) = tokio_mpsc::unbounded_channel::<Value>();
    let mut play_subscriptions = HashMap::<String, u64>::new();
    loop {
        tokio::select! {
            message = socket.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    let request: Value = match serde_json::from_str(&text) {
                        Ok(value) => value,
                        Err(_) => { if send(&mut socket, json!({"type":"error","protocol_version":1,"request_id":Value::Null,"error":{"code":"invalid_json","message":"Expected one JSON object."}})).await.is_err() { break; } continue; }
                    };
                    let request_id = request.get("request_id").cloned().unwrap_or(Value::Null);
                    if request.get("protocol_version").and_then(Value::as_u64) != Some(1) {
                        if send(&mut socket, error(request_id, "unsupported_version", "protocol_version must be 1")).await.is_err() { break; }
                        continue;
                    }
                    let kind = request.get("type").and_then(Value::as_str).unwrap_or("");
                    let payload = request.get("payload").cloned().unwrap_or_else(|| json!({}));
                    let result = match kind {
                        "games.list" => list_games(&state.db_path, &payload),
                        "matches.list" => list_matches(&state.db_path, &payload),
                        "matches.get" => get_match(&state.db_path, &payload),
                        "games.get" => get_game(&state.db_path, &payload),
                        "hands.list" => list_hands(&state.db_path, &payload),
                        "hands.get" => get_hand(&state.db_path, &payload),
                        "bots.list" => Ok(list_bots(&state)),
                        "bots.get" => get_bot(&state, &payload),
                        "games.create" => create_game(&state, &payload),
                        "matches.create" => create_match(&state, &payload),
                        "tournaments.list" => list_tournaments(&state.db_path, &payload),
                        "tournaments.get" => get_tournament(&state.db_path, &payload),
                        "tournaments.create" => create_tournament(&state, &payload),
                        "play.create" => create_play(&state, &payload),
                        "play.subscribe" => play_subscribe(&state, &payload, &play_tx, &mut play_subscriptions),
                        "play.unsubscribe" => play_unsubscribe(&state, &payload, &mut play_subscriptions),
                        "play.act" => play_act(&state, &payload),
                        "play.continue" => play_continue(&state, &payload),
                        "play.leave" => play_leave(&state, &payload),
                        "games.subscribe" => {
                            let id = payload.get("game_id").and_then(Value::as_str).unwrap_or("").to_owned();
                            if id.is_empty() { Err(("invalid_request", "game_id is required".into())) }
                            else {
                                let mut request = json!({"game_id":id,"hand_limit":MAX_LIMIT});
                                if let Some(include) = payload.get("include_hands") { request["include_hands"] = include.clone(); }
                                match get_game(&state.db_path, &request) { Ok(snapshot) => { subscribed.insert(id); Ok(json!({"snapshot":snapshot})) }, Err(error) => Err(error) }
                            }
                        }
                        "games.unsubscribe" => { if let Some(id) = payload.get("game_id").and_then(Value::as_str) { subscribed.remove(id); } Ok(json!({"unsubscribed":true})) }
                        _ => Err(("unknown_command", "Unsupported command type.".into())),
                    };
                    let is_error = result.is_err();
                    let response = match result { Ok(body) => json!({"protocol_version":1,"type":"response","request_id":request_id,"body":body}), Err((code,message)) => error(request_id,code,&message) };
                    if send(&mut socket, response).await.is_err() { break; }
                    if is_error && kind == "play.act" {
                        if let Ok(session) = play_session_for_payload(&state, &payload) {
                            let update = json!({"protocol_version":1,"type":"play.updated","game_id":session.game_id.to_string(),"state":session.latest_state()});
                            if send(&mut socket, update).await.is_err() { break; }
                        }
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {}
            },
            play_message = play_rx.recv() => if let Some(play_message) = play_message {
                if send(&mut socket, play_message).await.is_err() { break; }
            },
            event = receiver.recv() => if let Ok(event) = event {
                let game_id = event.get("game_id").and_then(Value::as_str).unwrap_or("");
                if matches!(event.get("type").and_then(Value::as_str), Some("games.changed" | "tournaments.changed")) || subscribed.contains(game_id) {
                    if send(&mut socket, event).await.is_err() { break; }
                }
            }
        }
    }
    for (game_id, subscriber_id) in play_subscriptions {
        if let Some(session) = state.play_sessions.lock().unwrap().get(&game_id).cloned() {
            session.unregister_subscriber(subscriber_id);
        }
    }
}
fn error(request_id: Value, code: &str, message: &str) -> Value {
    json!({"protocol_version":1,"type":"error","request_id":request_id,"error":{"code":code,"message":message}})
}
async fn send(socket: &mut WebSocket, value: Value) -> Result<(), axum::Error> { socket.send(Message::Text(value.to_string())).await }

fn open(path: &str) -> Result<Connection, ( &'static str, String)> {
    let connection = Connection::open(path).map_err(|_| ("storage_error", "Could not open game storage.".into()))?;
    connection.execute_batch("PRAGMA foreign_keys=ON").map_err(|_| ("storage_error", "Could not read game storage.".into()))?;
    Ok(connection)
}

fn list_games(path: &str, payload: &Value) -> Result<Value, (&'static str, String)> {
    let limit = payload.get("limit").and_then(Value::as_u64).unwrap_or(50).clamp(1, MAX_LIMIT as u64) as u32;
    let offset = payload.get("offset").and_then(Value::as_u64).unwrap_or(0).min(1_000_000);
    let status = payload.get("status").and_then(Value::as_str);
    let connection = open(path)?;
    let mut statement = connection.prepare("SELECT id,status,requested_hands,completed_hands,created_at,finished_at,stop_reason,match_id FROM games WHERE (?1 IS NULL OR status=?1) ORDER BY created_at DESC,id DESC LIMIT ?2 OFFSET ?3").map_err(|_| ("storage_error", "Could not list games.".into()))?;
    let rows = statement.query_map(params![status, limit, offset], |row| Ok(json!({"game_id":row.get::<_,i64>(0)?.to_string(),"status":row.get::<_,String>(1)?,"requested_hands":row.get::<_,u32>(2)?,"completed_hands":row.get::<_,u32>(3)?,"created_at":row.get::<_,i64>(4)?,"finished_at":row.get::<_,Option<i64>>(5)?,"stop_reason":row.get::<_,Option<String>>(6)?,"match_id":row.get::<_,Option<i64>>(7)?.map(|value|value.to_string())}))).map_err(|_| ("storage_error", "Could not list games.".into()))?;
    let mut games = Vec::new(); for row in rows { games.push(row.map_err(|_| ("storage_error", "Could not list games.".into()))?); }
    let next_offset=if games.len()==limit as usize {Some(offset+u64::from(limit))}else{None};
    Ok(json!({"games":games,"limit":limit,"next_offset":next_offset}))
}

fn game_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({"game_id":row.get::<_,i64>(0)?.to_string(),"status":row.get::<_,String>(1)?,"requested_hands":row.get::<_,u32>(2)?,"completed_hands":row.get::<_,u32>(3)?,"small_blind":row.get::<_,i64>(8)?.to_string(),"big_blind":row.get::<_,i64>(9)?.to_string(),"created_at":row.get::<_,i64>(4)?,"finished_at":row.get::<_,Option<i64>>(5)?,"stop_reason":row.get::<_,Option<String>>(6)?,"match_id":row.get::<_,Option<i64>>(7)?.map(|value|value.to_string())}))
}

fn backfill_legacy_matches(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut connection = Connection::open(path)?;
    connection.execute_batch("PRAGMA foreign_keys=ON")?;
    let tx = connection.transaction()?;
    let legacy = {
        let mut statement = tx.prepare("SELECT id,status,created_at,finished_at FROM games WHERE match_id IS NULL ORDER BY id ASC")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_,i64>(0)?, row.get::<_,String>(1)?, row.get::<_,i64>(2)?, row.get::<_,Option<i64>>(3)?)))?;
        let mut entries = Vec::new();
        for row in rows { entries.push(row?); }
        entries
    };
    for (game_id, game_status, created_at, finished_at) in legacy {
        let status = match game_status.as_str() { "completed" | "failed" | "stopped" => game_status.as_str(), _ => "running" };
        tx.execute("INSERT INTO matches(status,requested_games,created_at,finished_at) VALUES(?1,1,?2,?3)", params![status, created_at, finished_at])?;
        let match_id = tx.last_insert_rowid();
        tx.execute("UPDATE games SET match_id=?1 WHERE id=?2", params![match_id, game_id])?;
    }
    tx.commit()?;
    Ok(())
}

fn list_matches(path: &str, payload: &Value) -> Result<Value, (&'static str, String)> {
    let limit = payload.get("limit").and_then(Value::as_u64).unwrap_or(50).clamp(1, MAX_LIMIT as u64) as u32;
    let offset = payload.get("offset").and_then(Value::as_u64).unwrap_or(0).min(1_000_000);
    let status = payload.get("status").and_then(Value::as_str);
    let connection = open(path)?;
    let entries = {
        let mut statement = connection.prepare("SELECT id,status,requested_games,created_at,finished_at FROM matches WHERE (?1 IS NULL OR status=?1) ORDER BY created_at DESC,id DESC LIMIT ?2 OFFSET ?3").map_err(|_| ("storage_error","Could not list matches.".into()))?;
        let rows = statement.query_map(params![status, limit, offset], |row| Ok((row.get::<_,i64>(0)?, row.get::<_,String>(1)?, row.get::<_,i64>(2)?, row.get::<_,i64>(3)?, row.get::<_,Option<i64>>(4)?))).map_err(|_| ("storage_error","Could not list matches.".into()))?;
        let mut entries = Vec::new();
        for row in rows { entries.push(row.map_err(|_| ("storage_error","Could not list matches.".into()))?); }
        entries
    };
    let mut matches = Vec::new();
    for (id, status, requested_games, created_at, finished_at) in entries {
        let games = match_games(&connection, id, "Could not list matches.")?;
        let players = match_players(&connection, id, "Could not list matches.")?;
        matches.push(json!({"match_id":id.to_string(),"status":status,"requested_games":requested_games,"created_at":created_at,"finished_at":finished_at,"games":games,"players":players}));
    }
    let next_offset = if matches.len() == limit as usize { Some(offset + u64::from(limit)) } else { None };
    Ok(json!({"matches":matches,"limit":limit,"next_offset":next_offset}))
}

fn get_match(path: &str, payload: &Value) -> Result<Value, (&'static str, String)> {
    let id = payload.get("match_id").and_then(Value::as_str).and_then(|id| id.parse::<i64>().ok()).ok_or(("invalid_request","match_id must be a decimal string".into()))?;
    let connection = open(path)?;
    let (status, requested_games, created_at, finished_at) = connection.query_row("SELECT status,requested_games,created_at,finished_at FROM matches WHERE id=?1", [id], |row| Ok((row.get::<_,String>(0)?, row.get::<_,i64>(1)?, row.get::<_,i64>(2)?, row.get::<_,Option<i64>>(3)?))).optional().map_err(|_| ("storage_error","Could not read match.".into()))?.ok_or(("not_found","Match not found.".into()))?;
    let games = match_games(&connection, id, "Could not read match games.")?;
    let players = match_players(&connection, id, "Could not read match players.")?;
    Ok(json!({"match":{"match_id":id.to_string(),"status":status,"requested_games":requested_games,"created_at":created_at,"finished_at":finished_at,"games":games,"players":players}}))
}

fn match_players(connection: &Connection, match_id: i64, message: &'static str) -> Result<Vec<Value>, (&'static str, String)> {
    let mut statement = connection.prepare("SELECT gp.player_id,p.name,MIN(gp.seat) AS first_seat FROM game_players gp JOIN games g ON g.id=gp.game_id JOIN players p ON p.id=gp.player_id WHERE g.match_id=?1 GROUP BY gp.player_id,p.name ORDER BY first_seat ASC,gp.player_id ASC").map_err(|_| ("storage_error", message.into()))?;
    let rows = statement.query_map([match_id], |row| Ok(json!({"player_id":row.get::<_,i64>(0)?.to_string(),"name":row.get::<_,String>(1)?}))).map_err(|_| ("storage_error", message.into()))?;
    let mut players = Vec::new();
    for row in rows { players.push(row.map_err(|_| ("storage_error", message.into()))?); }
    Ok(players)
}

fn match_games(connection: &Connection, match_id: i64, message: &'static str) -> Result<Vec<Value>, (&'static str, String)> {
    let mut games = {
        let mut statement = connection.prepare("SELECT id,status,requested_hands,completed_hands,created_at,finished_at,stop_reason,match_id,small_blind,big_blind FROM games WHERE match_id=?1 ORDER BY id ASC").map_err(|_| ("storage_error", message.into()))?;
        let rows = statement.query_map([match_id], game_row).map_err(|_| ("storage_error", message.into()))?;
        let mut games = Vec::new();
        for row in rows { games.push(row.map_err(|_| ("storage_error", message.into()))?); }
        games
    };
    for game in &mut games {
        let game_id = game.get("game_id").and_then(Value::as_str).and_then(|value| value.parse::<i64>().ok()).unwrap_or_default();
        let status = game.get("status").and_then(Value::as_str).unwrap_or("");
        game["winners"] = Value::Array(game_winners(connection, game_id, status, message)?);
    }
    Ok(games)
}

fn game_winners(connection: &Connection, game_id: i64, status: &str, message: &'static str) -> Result<Vec<Value>, (&'static str, String)> {
    if status != "completed" && status != "stopped" { return Ok(Vec::new()); }
    let mut statement = connection.prepare("SELECT gp.player_id,p.name FROM game_players gp JOIN players p ON p.id=gp.player_id WHERE gp.game_id=?1 AND gp.final_stack IS NOT NULL AND gp.final_stack=(SELECT MAX(final_stack) FROM game_players WHERE game_id=?1) ORDER BY gp.seat ASC").map_err(|_| ("storage_error", message.into()))?;
    let rows = statement.query_map([game_id], |row| Ok(json!({"player_id":row.get::<_,i64>(0)?.to_string(),"name":row.get::<_,String>(1)?}))).map_err(|_| ("storage_error", message.into()))?;
    let mut winners = Vec::new();
    for row in rows { winners.push(row.map_err(|_| ("storage_error", message.into()))?); }
    Ok(winners)
}

fn get_game(path: &str, payload: &Value) -> Result<Value, (&'static str, String)> {
    let id = payload.get("game_id").and_then(Value::as_str).and_then(|id| id.parse::<i64>().ok()).ok_or(("invalid_request","game_id must be a decimal string".into()))?;
    let limit = payload.get("hand_limit").and_then(Value::as_u64).unwrap_or(50).clamp(1, MAX_LIMIT as u64) as u32;
    let include_hands = include_hands_option(payload)?;
    let connection = open(path)?;
    let game = connection.query_row("SELECT id,status,variant,requested_hands,completed_hands,small_blind,big_blind,initial_stack,seed,stop_reason,created_at,finished_at,failure_message,match_id FROM games WHERE id=?1",[id],|row|{let stored_reason=row.get::<_,Option<String>>(9)?;let stop_reason=stored_reason.map(|value|match value.as_str(){"RequestedHandsComplete"=>"requested_hands_complete","FewerThanTwoPlayersWithChips"=>"fewer_than_two_players_with_chips","PlayerLeft"=>"player_left",_=>"other"});Ok(json!({"game_id":row.get::<_,i64>(0)?.to_string(),"status":row.get::<_,String>(1)?,"variant":row.get::<_,String>(2)?,"requested_hands":row.get::<_,u32>(3)?,"completed_hands":row.get::<_,u32>(4)?,"small_blind":row.get::<_,i64>(5)?.to_string(),"big_blind":row.get::<_,i64>(6)?.to_string(),"initial_stack":row.get::<_,i64>(7)?.to_string(),"seed":row.get::<_,i64>(8)?.to_string(),"stop_reason":stop_reason,"created_at":row.get::<_,i64>(10)?,"finished_at":row.get::<_,Option<i64>>(11)?,"failure":row.get::<_,Option<String>>(12)?,"match_id":row.get::<_,Option<i64>>(13)?.map(|value|value.to_string())}))}).optional().map_err(|_| ("storage_error","Could not read game.".into()))?.ok_or(("not_found","Game not found.".into()))?;
    let mut participants_statement = connection.prepare("SELECT player_id,name,seat,starting_stack,final_stack,chip_delta,players.kind='human' FROM game_players JOIN players ON players.id=game_players.player_id WHERE game_id=?1 ORDER BY seat").map_err(|_| ("storage_error","Could not read participants.".into()))?;
    let participants_iter = participants_statement.query_map([id], |row|Ok(json!({"player_id":row.get::<_,i64>(0)?.to_string(),"name":row.get::<_,String>(1)?,"seat":row.get::<_,u16>(2)?,"starting_stack":row.get::<_,i64>(3)?.to_string(),"final_stack":row.get::<_,Option<i64>>(4)?.map(|value|value.to_string()),"chip_delta":row.get::<_,Option<i64>>(5)?.map(|value|value.to_string()),"is_human":row.get::<_,bool>(6)?}))).map_err(|_| ("storage_error","Could not read participants.".into()))?;
    let mut participants = Vec::new(); for row in participants_iter { participants.push(row.map_err(|_| ("storage_error","Could not read participants.".into()))?); }
    let partial = game["status"] == "running" || game["status"] == "queued";
    if !include_hands {
        return Ok(json!({"game":game,"participants":participants,"partial":partial}));
    }
    let mut hands_statement = connection.prepare("SELECT public_json, uuid FROM hands WHERE game_id=?1 ORDER BY hand_number DESC LIMIT ?2").map_err(|_| ("storage_error","Could not read hands.".into()))?;
    let hand_iter = hands_statement.query_map(params![id,limit], |row| Ok((row.get::<_,Option<String>>(0)?, row.get::<_,Option<String>>(1)?))).map_err(|_| ("storage_error","Could not read hands.".into()))?;
    let mut hands = Vec::new();
    for row in hand_iter {
        let (data, row_uuid) = row.map_err(|_| ("storage_error","Could not read hands.".into()))?;
        if let Some(data) = data {
            if let Ok(mut value) = serde_json::from_str::<Value>(&data) {
                if let Some(uuid) = row_uuid.filter(|uuid| !uuid.is_empty()) { value["uuid"] = json!(uuid); }
                else if value.get("uuid").and_then(Value::as_str).is_none_or(str::is_empty) {
                    if let Some(hand_id) = value.get("hand_id").and_then(Value::as_str) { value["uuid"] = json!(hand_id); }
                }
                hands.push(value);
            }
        }
    }
    hands.reverse();
    Ok(json!({"game":game,"participants":participants,"hands":hands,"partial":partial}))
}

fn include_hands_option(payload: &Value) -> Result<bool, (&'static str, String)> {
    match payload.get("include_hands") {
        None => Ok(true),
        Some(Value::Bool(value)) => Ok(*value),
        _ => Err(("invalid_request", "include_hands must be a boolean.".into())),
    }
}

fn parse_hand_number_value(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_u64().and_then(|raw| i64::try_from(raw).ok()),
        Value::String(raw) if !raw.is_empty() && raw.chars().all(|character| character.is_ascii_digit()) => raw.parse::<i64>().ok(),
        _ => None,
    }
}

fn parse_hand_game_id(payload: &Value) -> Result<i64, (&'static str, String)> {
    let raw = payload.get("game_id").and_then(Value::as_str).ok_or(("invalid_request", "game_id must be a decimal string.".into()))?;
    if raw.is_empty() || !raw.chars().all(|character| character.is_ascii_digit()) {
        return Err(("invalid_request", "game_id must be a decimal string.".into()));
    }
    raw.parse::<i64>().map_err(|_| ("invalid_request", "game_id is out of range.".into()))
}

fn hand_list_limit(payload: &Value) -> Result<i64, (&'static str, String)> {
    match payload.get("limit") {
        None | Some(Value::Null) => Ok(50),
        Some(value) => {
            let raw = parse_hand_number_value(value).ok_or(("invalid_request", "limit must be a non-negative whole number.".into()))?;
            Ok(raw.clamp(1, i64::from(MAX_LIMIT)))
        }
    }
}

fn optional_hand_cursor(payload: &Value, key: &str) -> Result<Option<i64>, (&'static str, String)> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => parse_hand_number_value(value).map(Some).ok_or(("invalid_request", format!("{key} must be a non-negative whole number."))),
    }
}

fn ensure_game_exists(connection: &Connection, game_id: i64) -> Result<(), (&'static str, String)> {
    let exists: Option<i64> = connection.query_row("SELECT id FROM games WHERE id=?1", [game_id], |row| row.get(0)).optional().map_err(|_| ("storage_error", "Could not read game.".into()))?;
    exists.map(|_| ()).ok_or(("not_found", "Game not found.".into()))
}

fn game_seats(connection: &Connection, game_id: i64) -> Result<std::collections::HashMap<i64, u16>, (&'static str, String)> {
    let mut statement = connection.prepare("SELECT player_id, seat FROM game_players WHERE game_id=?1 ORDER BY seat ASC").map_err(|_| ("storage_error", "Could not read game seats.".into()))?;
    let rows = statement.query_map([game_id], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, u16>(1)?))).map_err(|_| ("storage_error", "Could not read game seats.".into()))?;
    let mut seats = std::collections::HashMap::new();
    for row in rows { let (player_id, seat) = row.map_err(|_| ("storage_error", "Could not read game seats.".into()))?; seats.insert(player_id, seat); }
    Ok(seats)
}

fn sanitize_string_array(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect()).unwrap_or_default()
}

fn sanitize_event(event: &Value) -> Option<Value> {
    let object = event.as_object()?;
    let kind = object.get("type").and_then(Value::as_str)?;
    let mut output = serde_json::Map::new();
    output.insert("type".into(), json!(kind));
    let copy_string = |output: &mut serde_json::Map<String, Value>, key: &str| {
        if let Some(value) = object.get(key) {
            if let Some(text) = value.as_str() { output.insert(key.into(), json!(text)); }
            else if value.is_null() && key == "total" { output.insert(key.into(), Value::Null); }
        }
    };
    match kind {
        "hand_started" => { copy_string(&mut output, "hand_id"); copy_string(&mut output, "button"); }
        "blind_posted" => { copy_string(&mut output, "player_id"); copy_string(&mut output, "amount"); if let Some(big) = object.get("big").and_then(Value::as_bool) { output.insert("big".into(), json!(big)); } }
        "cards_dealt" => { copy_string(&mut output, "player_id"); }
        "action" => { copy_string(&mut output, "player_id"); copy_string(&mut output, "action"); copy_string(&mut output, "total"); copy_string(&mut output, "paid"); }
        "street_advanced" => { copy_string(&mut output, "street"); }
        "board_dealt" => { output.insert("cards".into(), json!(sanitize_string_array(object.get("cards")))); }
        "player_folded" | "player_all_in" => { copy_string(&mut output, "player_id"); }
        "pot_awarded" => { copy_string(&mut output, "amount"); output.insert("winners".into(), json!(sanitize_string_array(object.get("winners")))); }
        "hand_completed" => { copy_string(&mut output, "hand_id"); }
        _ => {}
    }
    Some(Value::Object(output))
}

fn sanitize_events(hand: &Value) -> Vec<Value> {
    hand.get("events").and_then(Value::as_array).map(|events| events.iter().filter_map(sanitize_event).collect()).unwrap_or_default()
}

fn board_from_events(events: &[Value]) -> Vec<String> {
    events.iter().rev().find_map(|event| {
        if event.get("type").and_then(Value::as_str) == Some("board_dealt") {
            Some(sanitize_string_array(event.get("cards")).into_iter().take(5).collect())
        } else { None }
    }).unwrap_or_default()
}

fn sanitize_awards(hand: &Value) -> Vec<Value> {
    hand.get("awards").and_then(Value::as_array).map(|awards| awards.iter().filter_map(|award| {
        let object = award.as_object()?;
        let amount = match object.get("amount")? {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.as_u64()?.to_string(),
            _ => return None,
        };
        let winners = sanitize_string_array(object.get("winners"));
        Some(json!({"amount": amount, "winners": winners}))
    }).collect()).unwrap_or_default()
}

fn sanitize_player_hole_cards(hand: &Value) -> Vec<Value> {
    hand.get("hole_cards").and_then(Value::as_array).map(|entries| entries.iter().filter_map(|entry| {
        let object = entry.as_object()?;
        let player_id = object.get("player_id")?.as_str()?;
        let cards = sanitize_string_array(object.get("cards")).into_iter().take(2).collect::<Vec<_>>();
        if cards.is_empty() { return None; }
        Some(json!({"player_id": player_id, "cards": cards}))
    }).collect()).unwrap_or_default()
}

fn parse_decimal(raw: &str) -> Option<i128> {
    if raw.is_empty() || !raw.chars().all(|character| character.is_ascii_digit()) { return None; }
    raw.parse::<i128>().ok()
}

fn decimal_value(value: Option<&Value>) -> Option<i128> {
    match value? {
        Value::String(text) => parse_decimal(text),
        Value::Number(number) => number.as_u64().map(i128::from),
        _ => None,
    }
}

fn awards_total(awards: &[Value]) -> i128 {
    awards.iter().filter_map(|award| decimal_value(award.get("amount"))).sum()
}

fn sanitized_stacks(hand: &Value, seats: &std::collections::HashMap<i64, u16>) -> Vec<(String, u16, i128)> {
    let mut stacks = Vec::new();
    if let Some(items) = hand.get("stacks").or_else(|| hand.get("final_stacks")).and_then(Value::as_array) {
        for (index, item) in items.iter().enumerate() {
            let Some(player_id) = item.get("player_id").and_then(Value::as_str) else { continue };
            let Some(amount) = decimal_value(item.get("stack")) else { continue };
            let parsed_id = player_id.parse::<i64>().ok();
            let seat = item.get("seat").and_then(Value::as_u64).and_then(|value| u16::try_from(value).ok())
                .or_else(|| parsed_id.and_then(|id| seats.get(&id).copied()))
                .unwrap_or(index as u16);
            stacks.push((player_id.to_owned(), seat, amount));
        }
    }
    stacks.sort_by_key(|(_, seat, _)| *seat);
    stacks
}

fn stacks_json(stacks: &[(String, u16, i128)]) -> Vec<Value> {
    stacks.iter().map(|(player_id, seat, stack)| json!({"player_id": player_id, "seat": seat, "stack": stack.to_string()})).collect()
}

fn starting_stacks(hand: &Value, final_stacks: &[(String, u16, i128)]) -> Vec<(String, u16, i128)> {
    let mut contributions: std::collections::HashMap<String, i128> = std::collections::HashMap::new();
    if let Some(events) = hand.get("events").and_then(Value::as_array) {
        for event in events {
            let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
            let player = event.get("player_id").and_then(Value::as_str);
            let amount = match kind {
                "blind_posted" => decimal_value(event.get("amount")).unwrap_or(0),
                "action" => decimal_value(event.get("paid")).unwrap_or(0),
                _ => continue,
            };
            if let Some(player) = player {
                *contributions.entry(player.to_owned()).or_insert(0) += amount;
            }
        }
    }
    let mut won: std::collections::HashMap<String, i128> = std::collections::HashMap::new();
    if let Some(awards) = hand.get("awards").and_then(Value::as_array) {
        for award in awards {
            let Some(amount) = decimal_value(award.get("amount")) else { continue };
            let winners = sanitize_string_array(award.get("winners"));
            if winners.is_empty() { continue; }
            let count = winners.len() as i128;
            let share = amount / count;
            let remainder = amount % count;
            for (index, winner) in winners.iter().enumerate() {
                let extra_chip = if (index as i128) < remainder { 1 } else { 0 };
                *won.entry(winner.clone()).or_insert(0) += share + extra_chip;
            }
        }
    }
    final_stacks.iter().map(|(player_id, seat, stack)| {
        let contributed = contributions.get(player_id).copied().unwrap_or(0);
        let awarded = won.get(player_id).copied().unwrap_or(0);
        (player_id.clone(), *seat, (stack + contributed - awarded).max(0))
    }).collect()
}

fn hand_payload_value(hand: &Value, hand_number: i64, hand_id: &str, uuid: &str, button_player_id: &str, small_blind: &str, big_blind: &str, seed: u64, seats: &std::collections::HashMap<i64, u16>) -> Value {
    let events = sanitize_events(hand);
    let awards = sanitize_awards(hand);
    let final_stacks = sanitized_stacks(hand, seats);
    let initial_stacks = starting_stacks(hand, &final_stacks);
    let mut hole_cards = sanitize_player_hole_cards(hand);
    if hole_cards.is_empty() {
        let button = button_player_id.parse::<u64>().ok();
        let hand_index = u32::try_from(hand_number).ok().filter(|number| *number > 0);
        if let (Some(button), Some(hand_index)) = (button, hand_index) {
            let stacks = initial_stacks.iter().filter_map(|(player_id, seat, stack)| {
                let player_id = player_id.parse::<u64>().ok()?;
                let stack = u64::try_from(*stack).ok()?;
                Some((player_id, *seat, stack))
            }).collect::<Vec<_>>();
            hole_cards = revealed_hole_cards(seed, hand_index, button, &stacks).into_iter().filter_map(|(player_id, cards)| {
                let cards = cards.iter().copied().map(card_code).collect::<Vec<_>>();
                (cards.len() == 2).then(|| json!({"player_id": player_id.to_string(), "cards": cards}))
            }).collect();
        }
    }
    let mut payload = json!({
        "hand_number": hand_number,
        "hand_id": hand_id,
        "uuid": uuid,
        "button_player_id": button_player_id,
        "small_blind": small_blind,
        "big_blind": big_blind,
        "starting_stacks": stacks_json(&initial_stacks),
        "board": board_from_events(&events),
        "events": events,
        "awards": awards,
        "final_stacks": stacks_json(&final_stacks),
    });
    if !hole_cards.is_empty() { payload["hole_cards"] = json!(hole_cards); }
    payload
}

fn summary_value(hand: &Value, hand_number: i64, hand_id: &str, uuid: &str, button_player_id: &str, seats: &std::collections::HashMap<i64, u16>) -> Value {
    let events = sanitize_events(hand);
    let awards = sanitize_awards(hand);
    let final_stacks = sanitized_stacks(hand, seats);
    json!({
        "hand_number": hand_number,
        "hand_id": hand_id,
        "uuid": uuid,
        "button_player_id": button_player_id,
        "board": board_from_events(&events),
        "awards": awards,
        "pot": awards_total(&awards).to_string(),
        "final_stacks": stacks_json(&final_stacks),
    })
}

fn hand_stored_fields(hand: &Value, row_hand_id: i64, row_button: i64) -> (String, String) {
    let hand_id = hand.get("hand_id").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| row_hand_id.to_string());
    let button = hand.get("button_player_id").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| row_button.to_string());
    (hand_id, button)
}

fn hand_uuid(hand: &Value, row_uuid: Option<&str>, hand_id: &str) -> String {
    row_uuid
        .filter(|uuid| !uuid.is_empty())
        .map(str::to_owned)
        .or_else(|| hand.get("uuid").and_then(Value::as_str).filter(|uuid| !uuid.is_empty()).map(str::to_owned))
        .unwrap_or_else(|| hand_id.to_owned())
}

fn hand_rows_beyond(connection: &Connection, game_id: i64, comparison: &str, threshold: i64) -> Result<bool, (&'static str, String)> {
    let sql = format!("SELECT EXISTS(SELECT 1 FROM hands WHERE game_id=?1 AND hand_number {comparison} ?2 AND public_json IS NOT NULL AND public_json<>'')");
    let exists: i64 = connection.query_row(&sql, params![game_id, threshold], |row| row.get(0)).map_err(|_| ("storage_error", "Could not read hands.".into()))?;
    Ok(exists != 0)
}

fn list_hands(path: &str, payload: &Value) -> Result<Value, (&'static str, String)> {
    let game_id = parse_hand_game_id(payload)?;
    let limit = hand_list_limit(payload)?;
    let before = optional_hand_cursor(payload, "before_hand_number")?;
    let after = optional_hand_cursor(payload, "after_hand_number")?;
    if before.is_some() && after.is_some() {
        return Err(("invalid_request", "Use either before_hand_number or after_hand_number, not both.".into()));
    }
    let connection = open(path)?;
    ensure_game_exists(&connection, game_id)?;
    let seats = game_seats(&connection, game_id)?;
    let fetch_limit = limit.saturating_add(1);
    let (mut rows, has_older, has_newer, ascending): (Vec<(i64, String, i64, i64, Option<String>)>, bool, bool, bool) = if let Some(cursor) = before {
        let mut statement = connection.prepare("SELECT hand_number, public_json, core_hand_id, button_player_id, uuid FROM hands WHERE game_id=?1 AND hand_number<?2 AND public_json IS NOT NULL AND public_json<>'' ORDER BY hand_number DESC LIMIT ?3").map_err(|_| ("storage_error", "Could not list hands.".into()))?;
        let mapped = statement.query_map(params![game_id, cursor, fetch_limit], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?, row.get::<_, i64>(3)?, row.get::<_, Option<String>>(4)?))).map_err(|_| ("storage_error", "Could not list hands.".into()))?;
        let mut rows = Vec::new(); for row in mapped { rows.push(row.map_err(|_| ("storage_error", "Could not list hands.".into()))?); }
        let extra = rows.len() as i64 > limit;
        if extra { rows.truncate(limit as usize); }
        let newest = rows.first().map(|row| row.0);
        let newer_exists = match newest {
            Some(hand_number) => hand_rows_beyond(&connection, game_id, ">", hand_number)?,
            None => hand_rows_beyond(&connection, game_id, ">=", cursor)?,
        };
        (rows, extra, newer_exists, true)
    } else if let Some(cursor) = after {
        let mut statement = connection.prepare("SELECT hand_number, public_json, core_hand_id, button_player_id, uuid FROM hands WHERE game_id=?1 AND hand_number>?2 AND public_json IS NOT NULL AND public_json<>'' ORDER BY hand_number ASC LIMIT ?3").map_err(|_| ("storage_error", "Could not list hands.".into()))?;
        let mapped = statement.query_map(params![game_id, cursor, fetch_limit], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?, row.get::<_, i64>(3)?, row.get::<_, Option<String>>(4)?))).map_err(|_| ("storage_error", "Could not list hands.".into()))?;
        let mut rows = Vec::new(); for row in mapped { rows.push(row.map_err(|_| ("storage_error", "Could not list hands.".into()))?); }
        let extra = rows.len() as i64 > limit;
        if extra { rows.truncate(limit as usize); }
        let oldest = rows.first().map(|row| row.0);
        let older_exists = match oldest {
            Some(hand_number) => hand_rows_beyond(&connection, game_id, "<", hand_number)?,
            None => hand_rows_beyond(&connection, game_id, "<=", cursor)?,
        };
        (rows, older_exists, extra, false)
    } else {
        let mut statement = connection.prepare("SELECT hand_number, public_json, core_hand_id, button_player_id, uuid FROM hands WHERE game_id=?1 AND public_json IS NOT NULL AND public_json<>'' ORDER BY hand_number DESC LIMIT ?2").map_err(|_| ("storage_error", "Could not list hands.".into()))?;
        let mapped = statement.query_map(params![game_id, fetch_limit], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?, row.get::<_, i64>(3)?, row.get::<_, Option<String>>(4)?))).map_err(|_| ("storage_error", "Could not list hands.".into()))?;
        let mut rows = Vec::new(); for row in mapped { rows.push(row.map_err(|_| ("storage_error", "Could not list hands.".into()))?); }
        let extra = rows.len() as i64 > limit;
        if extra { rows.truncate(limit as usize); }
        (rows, extra, false, true)
    };
    if ascending { rows.reverse(); }
    let mut summaries = Vec::new();
    for (hand_number, data, row_hand_id, row_button, row_uuid) in rows {
        let Ok(hand) = serde_json::from_str::<Value>(&data) else { continue };
        let (hand_id, button) = hand_stored_fields(&hand, row_hand_id, row_button);
        let uuid = hand_uuid(&hand, row_uuid.as_deref(), &hand_id);
        summaries.push(summary_value(&hand, hand_number, &hand_id, &uuid, &button, &seats));
    }
    Ok(json!({"hands": summaries, "has_older": has_older, "has_newer": has_newer}))
}

fn get_hand(path: &str, payload: &Value) -> Result<Value, (&'static str, String)> {
    let game_id = parse_hand_game_id(payload)?;
    let hand_number = payload.get("hand_number").and_then(parse_hand_number_value).ok_or(("invalid_request", "hand_number must be a non-negative whole number.".into()))?;
    let connection = open(path)?;
    let (small_blind, big_blind, seed): (String, String, i64) = connection.query_row("SELECT small_blind, big_blind, seed FROM games WHERE id=?1", [game_id], |row| Ok((row.get::<_, i64>(0)?.to_string(), row.get::<_, i64>(1)?.to_string(), row.get::<_, i64>(2)?))).optional().map_err(|_| ("storage_error", "Could not read game.".into()))?.ok_or(("not_found", "Game not found.".into()))?;
    let seats = game_seats(&connection, game_id)?;
    let stored = connection.query_row("SELECT public_json, core_hand_id, button_player_id, uuid FROM hands WHERE game_id=?1 AND hand_number=?2", params![game_id, hand_number], |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?, row.get::<_, Option<String>>(3)?))).optional().map_err(|_| ("storage_error", "Could not read hand.".into()))?.ok_or(("not_found", "Hand not found.".into()))?;
    let Some(data) = stored.0 else { return Err(("not_found", "Hand not found.".into())); };
    if data.trim().is_empty() { return Err(("not_found", "Hand not found.".into())); }
    let hand: Value = serde_json::from_str(&data).map_err(|_| ("storage_error", "Could not parse stored hand.".into()))?;
    let (hand_id, button) = hand_stored_fields(&hand, stored.1, stored.2);
    let uuid = hand_uuid(&hand, stored.3.as_deref(), &hand_id);
    let detail = hand_payload_value(&hand, hand_number, &hand_id, &uuid, &button, &small_blind, &big_blind, seed as u64, &seats);
    Ok(json!({"hand": detail}))
}

fn create_game(state: &AppState, payload: &Value) -> Result<Value, (&'static str, String)> {
    let ids = payload.get("bot_ids").and_then(Value::as_array).ok_or(("invalid_request","bot_ids must be an array".into()))?;
    if ids.len() < 2 { return Err(("invalid_request","At least two bots are required.".into())); }
    if ids.len() > u16::MAX as usize + 1 { return Err(("invalid_request","Too many bots for the supported seat range.".into())); }
    let mut selected = Vec::new(); let mut unique = HashSet::new();
    for id in ids {
        let id = id.as_str().ok_or(("invalid_request","Bot IDs must be strings.".into()))?;
        if !unique.insert(id) { return Err(("invalid_request","Bot IDs must be unique.".into())); }
        selected.push(state.bots.iter().find(|bot| bot.id == id).cloned().ok_or(("unknown_bot",format!("Bot '{id}' is not registered.")))?);
    }
    let hands = payload.get("hands").and_then(Value::as_u64).filter(|n| *n>0 && *n<=100_000).ok_or(("invalid_request","hands must be between 1 and 100000.".into()))? as u32;
    let initial = decimal(payload,"initial_stack")?;
    let small = decimal(payload,"small_blind")?; let big = decimal(payload,"big_blind")?;
    if initial==0 || small==0 || big<small { return Err(("invalid_request","Stack and blinds must be positive, and big blind must be at least the small blind.".into())); }
    let seed = payload.get("seed").and_then(Value::as_str).map(str::parse::<u64>).transpose().map_err(|_| ("invalid_request","seed must be an unsigned decimal string.".into()))?.unwrap_or_else(|| (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64).max(1));
    if initial>i64::MAX as u64 || small>i64::MAX as u64 || big>i64::MAX as u64 || seed>i64::MAX as u64 || selected.iter().any(|bot|bot.player_id>i64::MAX as u64) { return Err(("invalid_request","IDs, seed, blinds, and stack must fit SQLite's signed 64-bit storage.".into())); }
    let duplicate_player_id = selected.iter().map(|bot|bot.player_id).collect::<HashSet<_>>().len()!=selected.len();
    if duplicate_player_id { return Err(("invalid_registry","Registered bot player IDs must be unique.".into())); }
    let config=GameConfig{hands,initial_stack:Chips(initial),rules:HoldemRules{small_blind:Chips(small),big_blind:Chips(big)},seed};
    let match_id = match payload.get("match_id").and_then(Value::as_str) {
        Some(raw) => raw.parse::<i64>().map_err(|_| ("invalid_request","match_id must be a decimal string.".into()))?,
        None => create_single_game_match(&state.db_path)?,
    };
    let reserved_players = selected.iter().map(|bot| ReservedPlayer { player_id: bot.player_id, name: bot.name.clone(), is_human: false }).collect::<Vec<_>>();
    let reservation = reserve_game(&state.db_path, &config, &reserved_players, match_id)?;
    let game_id = reservation.to_string();
    let id_cell=Arc::new(AtomicU64::new(reservation as u64));
    let events=state.events.clone();
    let bot_config = state.bot_config;
    let players=selected.into_iter().enumerate().map(|(seat,bot)| GamePlayer{id:PlayerId(bot.player_id),name:bot.name.clone(),seat:seat as u16,agent:Box::new(ProcessAgent::new(bot,id_cell.clone(),events.clone(),bot_config))}).collect::<Vec<_>>();
    let db=state.db_path.clone();
    let worker_game_id=game_id.clone();
    std::thread::spawn(move || {
        let game_id=worker_game_id;
        let repository = match SqliteRepository::open(&db) { Ok(repo)=>repo, Err(error)=>{ eprintln!("admin-bff: cannot open matcher store for game {reservation}: {error}"); if let Ok(connection)=Connection::open(&db) { let _=connection.execute("UPDATE games SET status='failed',finished_at=unixepoch(),failure_message='Game storage could not be opened.' WHERE id=?1",[reservation]); let _=connection.execute("UPDATE matches SET status='failed',finished_at=unixepoch() WHERE id=(SELECT match_id FROM games WHERE id=?1) AND (SELECT COUNT(*) FROM games WHERE match_id=matches.id)=requested_games AND NOT EXISTS(SELECT 1 FROM games WHERE match_id=matches.id AND status IN ('queued','running'))",[reservation]); } let _=events.send(json!({"protocol_version":1,"type":"game.updated","game_id":game_id,"status":"failed","failure":"Game storage could not be opened."})); let _=events.send(json!({"protocol_version":1,"type":"games.changed","game_id":game_id})); return; } };
        let observer=BroadcastRepository{inner:repository,events:events.clone(),game_id:reservation,db_path:db.clone(),play:None};
        let result=play_game(config,players,&observer);
        if let Err(error)=result {
            eprintln!("admin-bff: game {reservation} failed: {error}");
            let failure="Game execution failed. Check the BFF server log for details.";
            if let Ok(connection)=Connection::open(&db) { let _=connection.execute("UPDATE games SET status='failed',finished_at=unixepoch(),failure_message=?1 WHERE id=?2",params![failure,reservation]); let _=connection.execute("UPDATE matches SET status='failed',finished_at=unixepoch() WHERE id=(SELECT match_id FROM games WHERE id=?1) AND (SELECT COUNT(*) FROM games WHERE match_id=matches.id)=requested_games AND NOT EXISTS(SELECT 1 FROM games WHERE match_id=matches.id AND status IN ('queued','running'))",[reservation]); }
            let _=events.send(json!({"protocol_version":1,"type":"game.updated","game_id":game_id,"status":"failed","failure":failure}));
            let _=events.send(json!({"protocol_version":1,"type":"games.changed","game_id":game_id}));
        }
    });
    let _=state.events.send(json!({"protocol_version":1,"type":"games.changed","game_id":game_id}));
    Ok(json!({"accepted":true,"game_id":game_id,"status":"queued"}))
}

fn create_single_game_match(path: &str) -> Result<i64, (&'static str, String)> {
    let connection = open(path)?;
    connection.execute("INSERT INTO matches(status,requested_games,created_at) VALUES('running',1,unixepoch())", [])
        .map_err(|_| ("storage_error", "Could not create match.".into()))?;
    Ok(connection.last_insert_rowid())
}

fn create_match(state: &AppState, payload: &Value) -> Result<Value, (&'static str, String)> {
    let count = payload.get("games").and_then(Value::as_u64).filter(|n| *n > 0 && *n <= 100)
        .ok_or(("invalid_request", "games must be between 1 and 100.".into()))?;
    let _repository = SqliteRepository::open(&state.db_path).map_err(|_| ("storage_error", "Could not initialize game storage.".into()))?;
    let connection = open(&state.db_path)?;
    connection.execute("INSERT INTO matches(status,requested_games,created_at) VALUES('running',?1,unixepoch())", [count])
        .map_err(|_| ("storage_error", "Could not create match.".into()))?;
    let match_id = connection.last_insert_rowid().to_string();
    let mut game_ids = Vec::with_capacity(count as usize);
    for index in 0..count {
        let mut game_payload = payload.clone();
        game_payload.as_object_mut().expect("payload is an object").remove("games");
        game_payload["match_id"] = json!(match_id);
        if let Some(seed) = payload.get("seed").and_then(Value::as_str).and_then(|value| value.parse::<u64>().ok()) {
            let next = seed.checked_add(index).filter(|value| *value <= i64::MAX as u64)
                .ok_or(("invalid_request", "Seed is too large for the selected number of games.".into()))?;
            game_payload["seed"] = json!(next.to_string());
        }
        let result = create_game(state, &game_payload)?;
        game_ids.push(result["game_id"].clone());
    }
    Ok(json!({"accepted":true,"match_id":match_id,"game_ids":game_ids,"status":"queued"}))
}
const TOURNAMENT_DEFAULT_ROUNDS: u32 = 3;
const TOURNAMENT_DEFAULT_HANDS: u32 = 20;

#[derive(Clone, Debug)]
struct TournamentEntrant {
    player_id: i64,
    bot_id: String,
    name: String,
}

#[derive(Clone, Debug)]
struct TournamentRow {
    id: i64,
    status: String,
    format: String,
    rounds: u32,
    completed_rounds: u32,
    hands: u32,
    initial_stack: i64,
    small_blind: i64,
    big_blind: i64,
    seed: i64,
    created_at: i64,
    finished_at: Option<i64>,
    failure_message: Option<String>,
}

#[derive(Clone, Debug)]
struct TournamentPairingRow {
    round_number: u32,
    board_number: u32,
    player_a_id: i64,
    player_b_id: Option<i64>,
    bye_player_id: Option<i64>,
    match_id: Option<i64>,
    game_id: Option<i64>,
    status: String,
}

#[derive(Clone, Debug)]
struct SwissMatchup {
    player_a: i64,
    player_b: Option<i64>,
}

#[derive(Default)]
struct PairingHistory {
    meetings: HashMap<(i64, i64), (u32, u32)>,
    byes: HashMap<i64, u32>,
    seat0: HashMap<i64, u32>,
}

#[derive(Clone, Debug)]
struct TournamentStanding {
    entry: TournamentEntrant,
    played: u32,
    wins: u32,
    losses: u32,
    draws: u32,
    byes: u32,
    points2: i64,
    buchholz2: i64,
    net_chips: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PairingCost {
    rematches: u64,
    recent: u64,
    gap_sum: i64,
    gap_max: i64,
    rank_gap: i64,
    pairs: Vec<(usize, usize)>,
}

fn ensure_tournament_schema(path: &str) -> Result<(), rusqlite::Error> {
    let connection = Connection::open(path)?;
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.execute_batch("PRAGMA foreign_keys=ON;
        CREATE TABLE IF NOT EXISTS tournaments(
            id INTEGER PRIMARY KEY,
            status TEXT NOT NULL DEFAULT 'queued',
            format TEXT NOT NULL DEFAULT 'swiss',
            rounds INTEGER NOT NULL,
            completed_rounds INTEGER NOT NULL DEFAULT 0,
            hands INTEGER NOT NULL,
            initial_stack INTEGER NOT NULL,
            small_blind INTEGER NOT NULL,
            big_blind INTEGER NOT NULL,
            seed INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            finished_at INTEGER,
            failure_message TEXT
        );
        CREATE TABLE IF NOT EXISTS tournament_entrants(
            tournament_id INTEGER NOT NULL REFERENCES tournaments(id),
            player_id INTEGER NOT NULL,
            bot_id TEXT NOT NULL,
            name TEXT NOT NULL,
            entrant_order INTEGER NOT NULL,
            PRIMARY KEY(tournament_id, player_id)
        );
        CREATE TABLE IF NOT EXISTS tournament_pairings(
            tournament_id INTEGER NOT NULL REFERENCES tournaments(id),
            round_number INTEGER NOT NULL,
            board_number INTEGER NOT NULL,
            player_a_id INTEGER NOT NULL,
            player_b_id INTEGER,
            bye_player_id INTEGER,
            match_id INTEGER,
            game_id INTEGER,
            status TEXT NOT NULL DEFAULT 'queued',
            PRIMARY KEY(tournament_id, round_number, board_number)
        );
        CREATE INDEX IF NOT EXISTS tournament_pairings_tournament
            ON tournament_pairings(tournament_id, round_number, board_number);")?;
    Ok(())
}

fn recover_interrupted_tournaments(path: &str) -> Result<(), rusqlite::Error> {
    let connection = Connection::open(path)?;
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.execute(
        "UPDATE tournaments SET status='failed',finished_at=COALESCE(finished_at,unixepoch()),failure_message='Tournament was interrupted by a server restart.' WHERE status IN ('queued','running')",
        [],
    )?;
    Ok(())
}

fn tournament_db(path: &str) -> Result<Connection, (&'static str, String)> {
    ensure_tournament_schema(path).map_err(|_| ("storage_error", "Could not initialize tournament storage.".into()))?;
    let connection = open(path)?;
    connection.busy_timeout(Duration::from_secs(5)).map_err(|_| ("storage_error", "Could not initialize tournament storage.".into()))?;
    Ok(connection)
}

fn load_tournament(connection: &Connection, tournament_id: i64) -> Result<Option<TournamentRow>, (&'static str, String)> {
    connection.query_row(
        "SELECT id,status,format,rounds,completed_rounds,hands,initial_stack,small_blind,big_blind,seed,created_at,finished_at,failure_message FROM tournaments WHERE id=?1",
        [tournament_id],
        |row| Ok(TournamentRow {
            id: row.get(0)?,
            status: row.get(1)?,
            format: row.get(2)?,
            rounds: row.get(3)?,
            completed_rounds: row.get(4)?,
            hands: row.get(5)?,
            initial_stack: row.get(6)?,
            small_blind: row.get(7)?,
            big_blind: row.get(8)?,
            seed: row.get(9)?,
            created_at: row.get(10)?,
            finished_at: row.get(11)?,
            failure_message: row.get(12)?,
        }),
    )
    .optional()
    .map_err(|_| ("storage_error", "Could not read tournament.".into()))
}

fn load_tournament_entrants(connection: &Connection, tournament_id: i64) -> Result<Vec<TournamentEntrant>, (&'static str, String)> {
    let mut statement = connection
        .prepare("SELECT player_id,bot_id,name FROM tournament_entrants WHERE tournament_id=?1 ORDER BY entrant_order ASC")
        .map_err(|_| ("storage_error", "Could not read tournament entrants.".into()))?;
    let rows = statement
        .query_map([tournament_id], |row| Ok(TournamentEntrant { player_id: row.get(0)?, bot_id: row.get(1)?, name: row.get(2)? }))
        .map_err(|_| ("storage_error", "Could not read tournament entrants.".into()))?;
    let mut entrants = Vec::new();
    for row in rows {
        entrants.push(row.map_err(|_| ("storage_error", "Could not read tournament entrants.".into()))?);
    }
    Ok(entrants)
}

fn load_tournament_pairings(connection: &Connection, tournament_id: i64, before_round: Option<u32>) -> Result<Vec<TournamentPairingRow>, (&'static str, String)> {
    let before_round: Option<i64> = before_round.map(i64::from);
    let mut statement = connection
        .prepare("SELECT tp.round_number,tp.board_number,tp.player_a_id,tp.player_b_id,tp.bye_player_id,tp.match_id,tp.game_id,CASE WHEN tp.bye_player_id IS NOT NULL THEN 'bye' WHEN g.status IS NOT NULL THEN g.status ELSE tp.status END FROM tournament_pairings tp LEFT JOIN games g ON g.id=tp.game_id WHERE tp.tournament_id=?1 AND (?2 IS NULL OR tp.round_number < ?2) ORDER BY tp.round_number ASC,tp.board_number ASC")
        .map_err(|_| ("storage_error", "Could not read tournament pairings.".into()))?;
    let rows = statement
        .query_map(params![tournament_id, before_round], |row| Ok(TournamentPairingRow {
            round_number: row.get(0)?,
            board_number: row.get(1)?,
            player_a_id: row.get(2)?,
            player_b_id: row.get(3)?,
            bye_player_id: row.get(4)?,
            match_id: row.get(5)?,
            game_id: row.get(6)?,
            status: row.get(7)?,
        }))
        .map_err(|_| ("storage_error", "Could not read tournament pairings.".into()))?;
    let mut pairings = Vec::new();
    for row in rows {
        pairings.push(row.map_err(|_| ("storage_error", "Could not read tournament pairings.".into()))?);
    }
    Ok(pairings)
}

fn pairing_decided(status: &str) -> bool {
    status == "completed" || status == "stopped"
}

fn calculate_tournament_standings(
    connection: &Connection,
    entrants: &[TournamentEntrant],
    pairings: &[TournamentPairingRow],
) -> Result<Vec<TournamentStanding>, (&'static str, String)> {
    let mut standings: Vec<TournamentStanding> = entrants
        .iter()
        .cloned()
        .map(|entry| TournamentStanding { entry, played: 0, wins: 0, losses: 0, draws: 0, byes: 0, points2: 0, buchholz2: 0, net_chips: 0 })
        .collect();
    let index: HashMap<i64, usize> = entrants.iter().enumerate().map(|(position, entrant)| (entrant.player_id, position)).collect();
    for pairing in pairings {
        if let Some(bye_player) = pairing.bye_player_id {
            if let Some(&position) = index.get(&bye_player) {
                standings[position].byes += 1;
                standings[position].points2 += 2;
            }
            continue;
        }
        let (Some(player_a_id), Some(player_b_id)) = (Some(pairing.player_a_id), pairing.player_b_id) else { continue; };
        let (Some(&position_a), Some(&position_b)) = (index.get(&player_a_id), index.get(&player_b_id)) else { continue; };
        if let Some(game_id) = pairing.game_id {
            let mut statement = connection
                .prepare("SELECT player_id,final_stack-starting_stack FROM game_players WHERE game_id=?1 AND final_stack IS NOT NULL")
                .map_err(|_| ("storage_error", "Could not read tournament chip results.".into()))?;
            let rows = statement
                .query_map([game_id], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
                .map_err(|_| ("storage_error", "Could not read tournament chip results.".into()))?;
            for row in rows {
                let (player_id, delta) = row.map_err(|_| ("storage_error", "Could not read tournament chip results.".into()))?;
                if player_id == player_a_id {
                    standings[position_a].net_chips += delta;
                } else if player_id == player_b_id {
                    standings[position_b].net_chips += delta;
                }
            }
        }
        if !pairing_decided(&pairing.status) {
            continue;
        }
        let Some(game_id) = pairing.game_id else { continue; };
        let winners: HashSet<i64> = game_winners(connection, game_id, &pairing.status, "Could not read tournament results.")?
            .iter()
            .filter_map(|winner| winner.get("player_id").and_then(Value::as_str).and_then(|value| value.parse::<i64>().ok()))
            .collect();
        if winners.is_empty() {
            continue;
        }
        standings[position_a].played += 1;
        standings[position_b].played += 1;
        let a_won = winners.contains(&player_a_id);
        let b_won = winners.contains(&player_b_id);
        if a_won && b_won {
            standings[position_a].draws += 1;
            standings[position_b].draws += 1;
            standings[position_a].points2 += 1;
            standings[position_b].points2 += 1;
        } else if a_won {
            standings[position_a].wins += 1;
            standings[position_a].points2 += 2;
            standings[position_b].losses += 1;
        } else if b_won {
            standings[position_b].wins += 1;
            standings[position_b].points2 += 2;
            standings[position_a].losses += 1;
        }
    }
    let points: Vec<i64> = standings.iter().map(|standing| standing.points2).collect();
    for pairing in pairings {
        if pairing.bye_player_id.is_some() || !pairing_decided(&pairing.status) {
            continue;
        }
        let (Some(player_b_id), Some(game_id)) = (pairing.player_b_id, pairing.game_id) else { continue; };
        let (Some(&position_a), Some(&position_b)) = (index.get(&pairing.player_a_id), index.get(&player_b_id)) else { continue; };
        if game_id <= 0 {
            continue;
        }
        let add_b = points[position_b];
        standings[position_a].buchholz2 += add_b;
        let add_a = points[position_a];
        standings[position_b].buchholz2 += add_a;
    }
    standings.sort_by(|left, right| {
        right
            .points2
            .cmp(&left.points2)
            .then(right.buchholz2.cmp(&left.buchholz2))
            .then(right.wins.cmp(&left.wins))
            .then(right.net_chips.cmp(&left.net_chips))
            .then_with(|| left.entry.bot_id.to_ascii_lowercase().cmp(&right.entry.bot_id.to_ascii_lowercase()))
            .then_with(|| left.entry.player_id.cmp(&right.entry.player_id))
    });
    Ok(standings)
}

fn build_pairing_history(pairings: &[TournamentPairingRow]) -> PairingHistory {
    let mut history = PairingHistory::default();
    for pairing in pairings {
        if let Some(bye_player) = pairing.bye_player_id {
            *history.byes.entry(bye_player).or_default() += 1;
        }
        if let Some(player_b_id) = pairing.player_b_id {
            let player_a_id = pairing.player_a_id;
            let key = if player_a_id < player_b_id { (player_a_id, player_b_id) } else { (player_b_id, player_a_id) };
            let entry = history.meetings.entry(key).or_insert((0, 0));
            entry.0 += 1;
            entry.1 = entry.1.max(pairing.round_number);
            *history.seat0.entry(player_a_id).or_default() += 1;
        }
    }
    history
}

fn cmp_pairing_cost(left: &PairingCost, right: &PairingCost) -> std::cmp::Ordering {
    left.rematches
        .cmp(&right.rematches)
        .then(left.recent.cmp(&right.recent))
        .then(left.gap_sum.cmp(&right.gap_sum))
        .then(left.gap_max.cmp(&right.gap_max))
        .then(left.rank_gap.cmp(&right.rank_gap))
        .then_with(|| left.pairs.cmp(&right.pairs))
}

fn pairing_cost(pairs: &[(usize, usize)], standings: &[TournamentStanding], history: &PairingHistory, round: u32) -> PairingCost {
    let mut cost = PairingCost { rematches: 0, recent: 0, gap_sum: 0, gap_max: 0, rank_gap: 0, pairs: pairs.to_vec() };
    for &(left, right) in pairs {
        let left_id = standings[left].entry.player_id;
        let right_id = standings[right].entry.player_id;
        let key = if left_id < right_id { (left_id, right_id) } else { (right_id, left_id) };
        if let Some(&(meetings, last_round)) = history.meetings.get(&key) {
            cost.rematches += u64::from(meetings);
            if last_round > 0 {
                let distance = round.saturating_sub(last_round).max(1) as u64;
                cost.recent += 1_000u64.saturating_sub(distance);
            }
        }
        let gap = (standings[left].points2 - standings[right].points2).abs();
        cost.gap_sum += gap;
        cost.gap_max = cost.gap_max.max(gap);
        cost.rank_gap += (left as i64 - right as i64).abs();
    }
    cost
}

fn search_swiss_matchings(
    remaining: Vec<usize>,
    current: &mut Vec<(usize, usize)>,
    standings: &[TournamentStanding],
    history: &PairingHistory,
    round: u32,
    best: &mut Option<(PairingCost, Vec<(usize, usize)>)>,
) {
    if remaining.is_empty() {
        let cost = pairing_cost(current, standings, history, round);
        if best.as_ref().map_or(true, |(best_cost, _)| cmp_pairing_cost(&cost, best_cost).is_lt()) {
            *best = Some((cost, current.clone()));
        }
        return;
    }
    let first = remaining[0];
    for position in 1..remaining.len() {
        let second = remaining[position];
        let mut next = Vec::with_capacity(remaining.len() - 2);
        for (index, &value) in remaining.iter().enumerate() {
            if index != 0 && index != position {
                next.push(value);
            }
        }
        current.push((first, second));
        search_swiss_matchings(next, current, standings, history, round, best);
        current.pop();
    }
}

fn best_swiss_matching(standings: &[TournamentStanding], history: &PairingHistory, round: u32, indices: Vec<usize>) -> Vec<(usize, usize)> {
    if indices.len() <= 12 {
        let mut best = None;
        let mut current = Vec::new();
        search_swiss_matchings(indices, &mut current, standings, history, round, &mut best);
        return best.map(|(_, pairs)| pairs).unwrap_or_default();
    }
    let mut remaining = indices;
    let mut pairs = Vec::new();
    while remaining.len() >= 2 {
        let first = remaining.remove(0);
        let mut best_position = 0;
        let mut best_cost = None;
        for (position, &candidate) in remaining.iter().enumerate() {
            let cost = pairing_cost(&[(first, candidate)], standings, history, round);
            if best_cost.as_ref().map_or(true, |current: &PairingCost| cmp_pairing_cost(&cost, current).is_lt()) {
                best_position = position;
                best_cost = Some(cost);
            }
        }
        let second = remaining.remove(best_position);
        pairs.push((first, second));
    }
    pairs
}

fn pair_swiss_round(standings: &[TournamentStanding], history: &PairingHistory, round: u32) -> Vec<SwissMatchup> {
    if standings.len() < 2 {
        return Vec::new();
    }
    let bye_index = if standings.len() % 2 == 1 {
        let min_byes = standings.iter().map(|standing| history.byes.get(&standing.entry.player_id).copied().unwrap_or(0)).min().unwrap_or(0);
        standings.iter().enumerate().rev().find(|(_, standing)| history.byes.get(&standing.entry.player_id).copied().unwrap_or(0) == min_byes).map(|(index, _)| index)
    } else {
        None
    };
    let indices: Vec<usize> = (0..standings.len()).filter(|index| Some(*index) != bye_index).collect();
    let matching = best_swiss_matching(standings, history, round, indices);
    let mut scheduled: Vec<(String, String, i64, i64)> = Vec::new();
    for (left, right) in matching {
        let left_entry = &standings[left].entry;
        let right_entry = &standings[right].entry;
        let left_seat0 = history.seat0.get(&left_entry.player_id).copied().unwrap_or(0);
        let right_seat0 = history.seat0.get(&right_entry.player_id).copied().unwrap_or(0);
        let left_first = (left_seat0, left_entry.bot_id.as_str()) <= (right_seat0, right_entry.bot_id.as_str());
        let (player_a, player_b) = if left_first {
            ((left_entry.bot_id.clone(), left_entry.name.clone(), left_entry.player_id), right_entry)
        } else {
            ((right_entry.bot_id.clone(), right_entry.name.clone(), right_entry.player_id), left_entry)
        };
        scheduled.push((player_a.0, player_b.bot_id.clone(), player_a.2, player_b.player_id));
    }
    scheduled.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));
    let mut matchups: Vec<SwissMatchup> = scheduled
        .into_iter()
        .map(|(_, _, player_a, player_b)| SwissMatchup { player_a, player_b: Some(player_b) })
        .collect();
    if let Some(index) = bye_index {
        matchups.push(SwissMatchup { player_a: standings[index].entry.player_id, player_b: None });
    }
    matchups
}

fn tournament_entrants_json(entrants: &[TournamentEntrant]) -> Vec<Value> {
    entrants
        .iter()
        .map(|entrant| json!({"player_id": entrant.player_id.to_string(), "bot_id": entrant.bot_id, "name": entrant.name}))
        .collect()
}

fn tournament_standings_json(standings: &[TournamentStanding]) -> Vec<Value> {
    standings
        .iter()
        .map(|standing| json!({
            "player_id": standing.entry.player_id.to_string(),
            "bot_id": standing.entry.bot_id,
            "name": standing.entry.name,
            "played": standing.played,
            "wins": standing.wins,
            "losses": standing.losses,
            "draws": standing.draws,
            "byes": standing.byes,
            "points": standing.points2 as f64 / 2.0,
            "buchholz": standing.buchholz2 as f64 / 2.0,
            "net_chips": standing.net_chips.to_string(),
        }))
        .collect()
}

fn tournament_pairings_json(connection: &Connection, entrants: &[TournamentEntrant], pairings: &[TournamentPairingRow]) -> Result<Vec<Value>, (&'static str, String)> {
    let names: HashMap<i64, String> = entrants.iter().map(|entrant| (entrant.player_id, entrant.name.clone())).collect();
    let bots: HashMap<i64, String> = entrants.iter().map(|entrant| (entrant.player_id, entrant.bot_id.clone())).collect();
    let mut output = Vec::new();
    for pairing in pairings {
        let a_name = names.get(&pairing.player_a_id).cloned().unwrap_or_else(|| format!("Player {}", pairing.player_a_id));
        let b_name = pairing.player_b_id.and_then(|id| names.get(&id).cloned()).unwrap_or_default();
        let winner_ids: Vec<i64> = if let (Some(game_id), true) = (pairing.game_id, pairing_decided(&pairing.status)) {
            game_winners(connection, game_id, &pairing.status, "Could not read tournament results.")?
                .iter()
                .filter_map(|winner| winner.get("player_id").and_then(Value::as_str).and_then(|value| value.parse::<i64>().ok()))
                .collect()
        } else {
            Vec::new()
        };
        let result = if pairing.bye_player_id.is_some() {
            format!("{a_name} received a bye")
        } else if pairing_decided(&pairing.status) {
            if winner_ids.is_empty() {
                "No winner".to_string()
            } else if winner_ids.len() > 1 {
                "Draw".to_string()
            } else if winner_ids.first() == Some(&pairing.player_a_id) {
                format!("{a_name} beat {b_name}")
            } else {
                format!("{b_name} beat {a_name}")
            }
        } else if pairing.status == "failed" {
            "Game failed".to_string()
        } else if pairing.status == "running" {
            "In progress".to_string()
        } else {
            "Queued".to_string()
        };
        output.push(json!({
            "round": pairing.round_number,
            "board": pairing.board_number,
            "player_a": {"player_id": pairing.player_a_id.to_string(), "bot_id": bots.get(&pairing.player_a_id), "name": a_name},
            "player_b": pairing.player_b_id.map(|id| json!({"player_id": id.to_string(), "bot_id": bots.get(&id), "name": names.get(&id)})),
            "bye": pairing.bye_player_id.is_some(),
            "match_id": pairing.match_id.map(|value| value.to_string()),
            "game_id": pairing.game_id.map(|value| value.to_string()),
            "status": pairing.status,
            "winner_ids": winner_ids.iter().map(|id| id.to_string()).collect::<Vec<_>>(),
            "result": result,
        }));
    }
    Ok(output)
}

fn tournament_value(connection: &Connection, row: &TournamentRow, include_pairings: bool) -> Result<Value, (&'static str, String)> {
    let entrants = load_tournament_entrants(connection, row.id)?;
    let pairings = load_tournament_pairings(connection, row.id, None)?;
    let standings = calculate_tournament_standings(connection, &entrants, &pairings)?;
    let games: Vec<&TournamentPairingRow> = pairings.iter().filter(|pairing| pairing.player_b_id.is_some()).collect();
    let games_completed = games.iter().filter(|pairing| pairing_decided(&pairing.status)).count();
    let games_running = games.iter().filter(|pairing| pairing.status == "running").count();
    let mut value = json!({
        "tournament_id": row.id.to_string(),
        "status": row.status,
        "format": row.format,
        "mode": "heads_up",
        "rounds": row.rounds,
        "completed_rounds": row.completed_rounds,
        "hands": row.hands,
        "initial_stack": row.initial_stack.to_string(),
        "small_blind": row.small_blind.to_string(),
        "big_blind": row.big_blind.to_string(),
        "created_at": row.created_at,
        "finished_at": row.finished_at,
        "failure": row.failure_message,
        "entrant_count": entrants.len(),
        "entrants": tournament_entrants_json(&entrants),
        "standings": tournament_standings_json(&standings),
        "games_total": games.len(),
        "games_completed": games_completed,
        "games_running": games_running,
    });
    if include_pairings {
        value["pairings"] = Value::Array(tournament_pairings_json(connection, &entrants, &pairings)?);
    }
    Ok(value)
}

fn list_tournaments(path: &str, payload: &Value) -> Result<Value, (&'static str, String)> {
    let limit = payload.get("limit").and_then(Value::as_u64).unwrap_or(50).clamp(1, MAX_LIMIT as u64) as u32;
    let offset = payload.get("offset").and_then(Value::as_u64).unwrap_or(0).min(1_000_000);
    let status = payload.get("status").and_then(Value::as_str);
    let connection = tournament_db(path)?;
    let ids = {
        let mut statement = connection
            .prepare("SELECT id FROM tournaments WHERE (?1 IS NULL OR status=?1) ORDER BY created_at DESC,id DESC LIMIT ?2 OFFSET ?3")
            .map_err(|_| ("storage_error", "Could not list tournaments.".into()))?;
        let rows = statement
            .query_map(params![status, limit, offset], |row| row.get::<_, i64>(0))
            .map_err(|_| ("storage_error", "Could not list tournaments.".into()))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row.map_err(|_| ("storage_error", "Could not list tournaments.".into()))?);
        }
        ids
    };
    let mut tournaments = Vec::new();
    for id in &ids {
        let row = load_tournament(&connection, *id)?.ok_or(("storage_error", "Could not list tournaments.".into()))?;
        tournaments.push(tournament_value(&connection, &row, false)?);
    }
    let next_offset = if ids.len() == limit as usize { Some(offset + u64::from(limit)) } else { None };
    Ok(json!({"tournaments": tournaments, "limit": limit, "next_offset": next_offset}))
}

fn get_tournament(path: &str, payload: &Value) -> Result<Value, (&'static str, String)> {
    let id = payload
        .get("tournament_id")
        .and_then(Value::as_str)
        .and_then(|value| value.parse::<i64>().ok())
        .ok_or(("invalid_request", "tournament_id must be a decimal string.".into()))?;
    let connection = tournament_db(path)?;
    let row = load_tournament(&connection, id)?.ok_or(("not_found", "Tournament not found.".into()))?;
    Ok(json!({"tournament": tournament_value(&connection, &row, true)?}))
}

fn optional_decimal(payload: &Value, key: &str, default: u64) -> Result<u64, (&'static str, String)> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::String(value)) => value.parse::<u64>().map_err(|_| ("invalid_request", format!("{key} must be an unsigned decimal string."))),
        _ => Err(("invalid_request", format!("{key} must be an unsigned decimal string."))),
    }
}

fn create_tournament(state: &AppState, payload: &Value) -> Result<Value, (&'static str, String)> {
    let format = payload
        .get("format")
        .or_else(|| payload.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("swiss")
        .trim()
        .to_ascii_lowercase();
    if format != "swiss" {
        return Err(("invalid_request", "Only Swiss tournaments are supported right now.".into()));
    }
    let rounds = match payload.get("rounds") {
        None | Some(Value::Null) => TOURNAMENT_DEFAULT_ROUNDS,
        Some(value) => value.as_u64().filter(|value| *value >= 1 && *value <= 100).ok_or(("invalid_request", "rounds must be a whole number from 1 to 100.".into()))? as u32,
    };
    let selected: Vec<BotSpec> = match payload.get("bot_ids") {
        None | Some(Value::Null) => state.bots.as_ref().clone(),
        Some(Value::Array(items)) if items.is_empty() => state.bots.as_ref().clone(),
        Some(Value::Array(items)) => {
            let mut selected = Vec::new();
            let mut unique = HashSet::new();
            for item in items {
                let id = item.as_str().ok_or(("invalid_request", "Bot IDs must be strings.".into()))?;
                if !unique.insert(id) {
                    return Err(("invalid_request", "Bot IDs must be unique.".into()));
                }
                selected.push(state.bots.iter().find(|bot| bot.id == id).cloned().ok_or(("unknown_bot", format!("Bot '{id}' is not registered.")))?);
            }
            selected
        }
        _ => return Err(("invalid_request", "bot_ids must be an array.".into())),
    };
    if selected.len() < 2 {
        return Err(("invalid_request", "At least two bots are required to start a tournament.".into()));
    }
    if selected.iter().map(|bot| bot.player_id).collect::<HashSet<_>>().len() != selected.len() {
        return Err(("invalid_registry", "Registered bot player IDs must be unique.".into()));
    }
    let hands = match payload.get("hands") {
        None | Some(Value::Null) => TOURNAMENT_DEFAULT_HANDS,
        Some(value) => value.as_u64().filter(|value| *value >= 1 && *value <= 100_000).ok_or(("invalid_request", "hands must be between 1 and 100000.".into()))? as u32,
    };
    let initial = optional_decimal(payload, "initial_stack", 200)?;
    let small = optional_decimal(payload, "small_blind", 1)?;
    let big = optional_decimal(payload, "big_blind", 2)?;
    if initial == 0 || small == 0 || big < small {
        return Err(("invalid_request", "Stack and blinds must be positive, and big blind must be at least the small blind.".into()));
    }
    let seed = match payload.get("seed") {
        None | Some(Value::Null) => (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64).max(1),
        Some(Value::String(value)) => value.parse::<u64>().map_err(|_| ("invalid_request", "seed must be an unsigned decimal string.".into()))?,
        _ => return Err(("invalid_request", "seed must be an unsigned decimal string.".into())),
    };
    let max_offset = u64::from(rounds).saturating_mul(1_000).saturating_add(1_000);
    if initial > i64::MAX as u64
        || small > i64::MAX as u64
        || big > i64::MAX as u64
        || seed > (i64::MAX as u64).saturating_sub(max_offset)
        || selected.iter().any(|bot| bot.player_id > i64::MAX as u64)
    {
        return Err(("invalid_request", "IDs, seed, blinds, and stack must fit SQLite's signed 64-bit storage.".into()));
    }
    let mut connection = tournament_db(&state.db_path)?;
    let tx = connection.transaction().map_err(|_| ("storage_error", "Could not create tournament.".into()))?;
    tx.execute(
        "INSERT INTO tournaments(status,format,rounds,hands,initial_stack,small_blind,big_blind,seed,created_at) VALUES('queued',?1,?2,?3,?4,?5,?6,?7,unixepoch())",
        params![format, i64::from(rounds), i64::from(hands), initial as i64, small as i64, big as i64, seed as i64],
    )
    .map_err(|_| ("storage_error", "Could not create tournament.".into()))?;
    let tournament_id = tx.last_insert_rowid();
    for (index, bot) in selected.iter().enumerate() {
        tx.execute(
            "INSERT INTO tournament_entrants(tournament_id,player_id,bot_id,name,entrant_order) VALUES(?1,?2,?3,?4,?5)",
            params![tournament_id, bot.player_id as i64, bot.id, bot.name, index as i64],
        )
        .map_err(|_| ("storage_error", "Could not create tournament.".into()))?;
    }
    tx.commit().map_err(|_| ("storage_error", "Could not create tournament.".into()))?;
    drop(connection);
    let thread_state = state.clone();
    thread::spawn(move || run_tournament(thread_state, tournament_id));
    broadcast_tournament_changed(state, tournament_id);
    Ok(json!({"accepted": true, "tournament_id": tournament_id.to_string(), "status": "queued"}))
}

fn broadcast_tournament_changed(state: &AppState, tournament_id: i64) {
    let _ = state.events.send(json!({"protocol_version": 1, "type": "tournaments.changed", "tournament_id": tournament_id.to_string()}));
}

fn run_tournament(state: AppState, tournament_id: i64) {
    if let Err(message) = run_tournament_inner(&state, tournament_id) {
        eprintln!("admin-bff: tournament {tournament_id} failed: {message}");
        if let Ok(connection) = tournament_db(&state.db_path) {
            let _ = connection.execute(
                "UPDATE tournaments SET status='failed',finished_at=COALESCE(finished_at,unixepoch()),failure_message=?1 WHERE id=?2 AND status!='completed'",
                params![message, tournament_id],
            );
        }
        broadcast_tournament_changed(&state, tournament_id);
    }
}

fn run_tournament_inner(state: &AppState, tournament_id: i64) -> Result<(), String> {
    let connection = tournament_db(&state.db_path).map_err(|(_, message)| message)?;
    connection
        .execute("UPDATE tournaments SET status='running',failure_message=NULL WHERE id=?1", [tournament_id])
        .map_err(|_| "Could not start tournament.".to_string())?;
    let row = load_tournament(&connection, tournament_id).map_err(|(_, message)| message)?.ok_or_else(|| "Tournament not found.".to_string())?;
    let entrants = load_tournament_entrants(&connection, tournament_id).map_err(|(_, message)| message)?;
    let entrants_by_player: HashMap<i64, TournamentEntrant> = entrants.iter().cloned().map(|entrant| (entrant.player_id, entrant)).collect();
    drop(connection);
    broadcast_tournament_changed(state, tournament_id);
    for round in 1..=row.rounds {
        let connection = tournament_db(&state.db_path).map_err(|(_, message)| message)?;
        let prior_pairings = load_tournament_pairings(&connection, tournament_id, Some(round)).map_err(|(_, message)| message)?;
        let standings = calculate_tournament_standings(&connection, &entrants, &prior_pairings).map_err(|(_, message)| message)?;
        let history = build_pairing_history(&prior_pairings);
        let matchups = pair_swiss_round(&standings, &history, round);
        drop(connection);
        {
            let mut connection = tournament_db(&state.db_path).map_err(|(_, message)| message)?;
            let tx = connection.transaction().map_err(|_| "Could not save tournament round.".to_string())?;
            for (index, matchup) in matchups.iter().enumerate() {
                let is_bye = matchup.player_b.is_none();
                tx.execute(
                    "INSERT INTO tournament_pairings(tournament_id,round_number,board_number,player_a_id,player_b_id,bye_player_id,status) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![
                        tournament_id,
                        i64::from(round),
                        (index + 1) as i64,
                        matchup.player_a,
                        matchup.player_b,
                        is_bye.then_some(matchup.player_a),
                        if is_bye { "bye" } else { "queued" }
                    ],
                )
                .map_err(|_| "Could not save tournament round.".to_string())?;
            }
            tx.commit().map_err(|_| "Could not save tournament round.".to_string())?;
        }
        let mut game_ids = Vec::new();
        for (index, matchup) in matchups.iter().enumerate() {
            let Some(player_b) = matchup.player_b else { continue; };
            let player_a_entrant = entrants_by_player.get(&matchup.player_a).ok_or_else(|| "Tournament entrant is missing.".to_string())?;
            let player_b_entrant = entrants_by_player.get(&player_b).ok_or_else(|| "Tournament entrant is missing.".to_string())?;
            let match_id = create_single_game_match(&state.db_path).map_err(|(_, message)| message)?;
            let seed = (row.seed as u64)
                .checked_add(u64::from(round - 1).saturating_mul(1_000))
                .and_then(|value| value.checked_add(index as u64))
                .ok_or_else(|| "Tournament seed is out of range.".to_string())?;
            let result = create_game(
                state,
                &json!({
                    "bot_ids": [player_a_entrant.bot_id, player_b_entrant.bot_id],
                    "hands": row.hands,
                    "initial_stack": row.initial_stack.to_string(),
                    "small_blind": row.small_blind.to_string(),
                    "big_blind": row.big_blind.to_string(),
                    "seed": seed.to_string(),
                    "match_id": match_id.to_string(),
                }),
            )
            .map_err(|(_, message)| message)?;
            let game_id: i64 = result["game_id"].as_str().and_then(|value| value.parse().ok()).ok_or_else(|| "Could not create tournament game.".to_string())?;
            let connection = tournament_db(&state.db_path).map_err(|(_, message)| message)?;
            connection
                .execute(
                    "UPDATE tournament_pairings SET match_id=?1,game_id=?2,status='queued' WHERE tournament_id=?3 AND round_number=?4 AND board_number=?5",
                    params![match_id, game_id, tournament_id, i64::from(round), (index + 1) as i64],
                )
                .map_err(|_| "Could not save tournament pairing.".to_string())?;
            game_ids.push(game_id);
        }
        broadcast_tournament_changed(state, tournament_id);
        loop {
            let connection = tournament_db(&state.db_path).map_err(|(_, message)| message)?;
            let mut pending = false;
            let mut failure = None;
            for game_id in &game_ids {
                let result: Option<(String, Option<String>)> = connection
                    .query_row("SELECT status,failure_message FROM games WHERE id=?1", [game_id], |row| Ok((row.get(0)?, row.get(1)?)))
                    .optional()
                    .map_err(|_| "Could not read tournament game status.".to_string())?;
                match result {
                    Some((status, message)) => {
                        if status == "failed" {
                            failure = Some(message.unwrap_or_else(|| "A tournament game failed.".into()));
                            break;
                        }
                        if status != "completed" && status != "stopped" {
                            pending = true;
                        }
                    }
                    None => {
                        failure = Some("A tournament game disappeared from storage.".into());
                        break;
                    }
                }
            }
            if let Some(failure) = failure {
                return Err(failure);
            }
            if !pending {
                break;
            }
            thread::sleep(Duration::from_millis(75));
        }
        let connection = tournament_db(&state.db_path).map_err(|(_, message)| message)?;
        connection
            .execute("UPDATE tournaments SET completed_rounds=?1 WHERE id=?2", params![i64::from(round), tournament_id])
            .map_err(|_| "Could not update tournament progress.".to_string())?;
        broadcast_tournament_changed(state, tournament_id);
    }
    let connection = tournament_db(&state.db_path).map_err(|(_, message)| message)?;
    connection
        .execute("UPDATE tournaments SET status='completed',completed_rounds=rounds,finished_at=unixepoch() WHERE id=?1", [tournament_id])
        .map_err(|_| "Could not complete tournament.".to_string())?;
    broadcast_tournament_changed(state, tournament_id);
    Ok(())
}

fn decimal(payload:&Value,key:&str)->Result<u64,(&'static str,String)>{ payload.get(key).and_then(Value::as_str).and_then(|value|value.parse().ok()).ok_or(("invalid_request",format!("{key} must be an unsigned decimal string."))) }

fn bot_type(bot:&BotSpec)->String{let mut hasher=DefaultHasher::new();bot.program.hash(&mut hasher);bot.args.hash(&mut hasher);format!("type-{:016x}",hasher.finish())}
fn bot_json(bot:&BotSpec)->Value{json!({"id":bot.id,"name":bot.name,"player_id":bot.player_id.to_string(),"bot_type":bot_type(bot),"description":bot.description.trim()})}
fn list_bots(state:&AppState)->Value{json!({"bots":state.bots.iter().map(bot_json).collect::<Vec<_>>()})}
fn get_bot(state:&AppState,payload:&Value)->Result<Value,(&'static str,String)>{
    let bot_id=payload.get("bot_id").and_then(Value::as_str).filter(|value|!value.is_empty()).ok_or(("invalid_request","bot_id must be a non-empty string.".into()))?;
    let bot=state.bots.iter().find(|bot|bot.id==bot_id).ok_or(("unknown_bot",format!("Bot '{bot_id}' is not registered.")))?;
    let connection=open(&state.db_path)?;
    let player_id=i64::try_from(bot.player_id).map_err(|_|("storage_error","Registered bot player ID is out of range.".into()))?;
    let games:i64=connection.query_row("SELECT COUNT(DISTINCT gp.game_id) FROM game_players gp JOIN games g ON g.id=gp.game_id WHERE gp.player_id=?1",[player_id],|row|row.get(0)).map_err(|_|("storage_error","Could not read bot statistics.".into()))?;
    let wins:i64=connection.query_row("SELECT COUNT(DISTINCT gp.game_id) FROM game_players gp JOIN games g ON g.id=gp.game_id WHERE gp.player_id=?1 AND g.status IN ('completed','stopped') AND gp.final_stack IS NOT NULL AND gp.final_stack=(SELECT MAX(final_stack) FROM game_players WHERE game_id=gp.game_id)",[player_id],|row|row.get(0)).map_err(|_|("storage_error","Could not read bot statistics.".into()))?;
    let mut statement=connection.prepare("SELECT m.id,m.status,m.requested_games,m.created_at,m.finished_at,(SELECT COUNT(DISTINCT gp.game_id) FROM games g JOIN game_players gp ON gp.game_id=g.id WHERE g.match_id=m.id AND gp.player_id=?1),(SELECT COUNT(DISTINCT gp.game_id) FROM games g JOIN game_players gp ON gp.game_id=g.id WHERE g.match_id=m.id AND gp.player_id=?1 AND g.status IN ('completed','stopped') AND gp.final_stack IS NOT NULL AND gp.final_stack=(SELECT MAX(final_stack) FROM game_players WHERE game_id=g.id)) FROM matches m WHERE EXISTS (SELECT 1 FROM games g JOIN game_players gp ON gp.game_id=g.id WHERE g.match_id=m.id AND gp.player_id=?1) ORDER BY m.created_at DESC,m.id DESC LIMIT 5").map_err(|_|("storage_error","Could not read bot matches.".into()))?;
    let rows=statement.query_map([player_id],|row|Ok(json!({"match_id":row.get::<_,i64>(0)?.to_string(),"status":row.get::<_,String>(1)?,"requested_games":row.get::<_,i64>(2)?,"created_at":row.get::<_,i64>(3)?,"finished_at":row.get::<_,Option<i64>>(4)?,"games":row.get::<_,i64>(5)?,"wins":row.get::<_,i64>(6)?}))).map_err(|_|("storage_error","Could not read bot matches.".into()))?;
    let mut recent_matches=Vec::new();
    for row in rows{recent_matches.push(row.map_err(|_|("storage_error","Could not read bot matches.".into()))?);}
    Ok(json!({"bot":bot_json(bot),"stats":{"games":games,"wins":wins},"recent_matches":recent_matches}))
}

fn reserve_game(path:&str,config:&GameConfig,players:&[ReservedPlayer],match_id:i64)->Result<i64,(&'static str,String)>{
    let _repository=SqliteRepository::open(path).map_err(|_|("storage_error","Could not initialize game storage.".into()))?;
    let mut connection=open(path)?;
    let tx=connection.transaction().map_err(|_|("storage_error","Could not reserve game.".into()))?;
    tx.execute("INSERT INTO games(status,variant,requested_hands,small_blind,big_blind,initial_stack,seed,created_at,match_id) VALUES('queued','texas_holdem',?1,?2,?3,?4,?5,unixepoch(),?6)",params![config.hands,config.rules.small_blind.0 as i64,config.rules.big_blind.0 as i64,config.initial_stack.0 as i64,config.seed as i64,match_id]).map_err(|_|("storage_error","Could not reserve game.".into()))?;
    let id=tx.last_insert_rowid();
    for (seat,player) in players.iter().enumerate(){let kind=if player.is_human{"human"}else{"agent"};tx.execute("INSERT INTO players(id,name,kind,created_at) VALUES(?1,?2,?3,unixepoch()) ON CONFLICT(id) DO UPDATE SET name=excluded.name,kind=excluded.kind",params![player.player_id as i64,player.name,kind]).map_err(|_|("storage_error","Could not register game players.".into()))?;tx.execute("INSERT INTO game_players(game_id,player_id,seat,starting_stack) VALUES(?1,?2,?3,?4)",params![id,player.player_id as i64,seat as u16,config.initial_stack.0 as i64]).map_err(|_|("storage_error","Could not register game players.".into()))?;}
    tx.commit().map_err(|_|("storage_error","Could not reserve game.".into()))?;
    Ok(id)
}

struct BroadcastRepository { inner: SqliteRepository, events: broadcast::Sender<Value>, game_id: i64, db_path:String, play: Option<Arc<PlaySession>> }
impl MatchRepository for BroadcastRepository {
    fn begin_game(&self,_config:&GameConfig,_players:&[GamePlayer])->Result<i64,String>{let connection=Connection::open(&self.db_path).map_err(|e|e.to_string())?;connection.execute("UPDATE games SET status='running' WHERE id=?1",[self.game_id]).map_err(|e|e.to_string())?;let id=self.game_id.to_string();let _=self.events.send(json!({"protocol_version":1,"type":"game.updated","game_id":id,"status":"running","completed_hands":0}));Ok(self.game_id)}
    fn record_hand(&self,game_id:i64,hand:&HandSummary,players:&[poker_core::Player])->Result<(),String>{
        self.inner.record_hand(game_id,hand,players)?;
        let mut summary=public_hand_json(hand,players);
        summary["protocol_version"]=json!(1);summary["type"]=json!("hand.completed");summary["game_id"]=json!(game_id.to_string());
        let _=self.events.send(summary);
        let _=self.events.send(json!({"protocol_version":1,"type":"game.updated","game_id":game_id.to_string(),"status":"running","completed_hands":hand.number}));
        if let Some(session)=&self.play {
            let previous=session.latest_state();
            let live_players=players.iter().filter(|player| player.stack.0>0).count();
            let pending_next_hand=!session.is_leaving() && hand.number < session.requested_hands && live_players>=2;
            { session.shared.lock().unwrap().at_boundary=pending_next_hand; }
            let state=play_result_snapshot(session,&previous,hand,players,pending_next_hand);
            session.publish_state(state);
        }
        Ok(())
    }
    fn finish_game(&self,game_id:i64,result:&matcher::GameResult)->Result<(),String>{
        self.inner.finish_game(game_id,result)?;
        let status=if result.stop_reason==StopReason::PlayerLeft{"stopped"}else{"completed"};
        let _=self.events.send(json!({"protocol_version":1,"type":"game.updated","game_id":game_id.to_string(),"status":status,"completed_hands":result.completed_hands}));
        let _=self.events.send(json!({"protocol_version":1,"type":"games.changed","game_id":game_id.to_string()}));
        if let Some(session)=&self.play { session.finish(status,None); }
        Ok(())
    }
    fn before_hand(&self,_game_id:i64,_next_hand_number:u32)->Result<HandControl,String>{
        match &self.play { Some(session)=>Ok(session.wait_before_hand()), None=>Ok(HandControl::Continue) }
    }
    fn on_hand_state(&self,_game_id:i64,hand:&HandContext,game:&Game,_events:&[Event])->Result<(),String>{
        if let Some(session)=&self.play {
            let view=game.public_view(Some(session.human_player_id)).map_err(|error|format!("{error:?}"))?;
            { let mut shared=session.shared.lock().unwrap(); shared.at_boundary=false; }
            let state=play_active_snapshot(session,hand,&view,None,"running");
            session.publish_state(state);
        }
        Ok(())
    }
}

fn bot_runtime_config_from_env() -> Result<BotRuntimeConfig, Box<dyn std::error::Error>> {
    let decision_timeout_ms = env_u64("ADMIN_BOT_DECISION_TIMEOUT_MS", DEFAULT_DECISION_TIMEOUT_MS, 1, MAX_TIMEOUT_MS)?;
    let startup_timeout_ms = env_u64("ADMIN_BOT_STARTUP_TIMEOUT_MS", DEFAULT_STARTUP_TIMEOUT_MS, 1, MAX_TIMEOUT_MS)?;
    let previous_hands_raw = env_u64("ADMIN_BOT_PREVIOUS_HANDS", DEFAULT_PREVIOUS_HANDS as u64, 0, MAX_PREVIOUS_HANDS as u64)?;
    Ok(BotRuntimeConfig {
        decision_timeout: Duration::from_millis(decision_timeout_ms),
        startup_timeout: Duration::from_millis(startup_timeout_ms),
        previous_hands: previous_hands_raw as usize,
    })
}

fn env_u64(name: &str, default: u64, min: u64, max: u64) -> Result<u64, Box<dyn std::error::Error>> {
    match env::var(name) {
        Ok(raw) => parse_bounded_config_value(name, Some(&raw), default, min, max),
        Err(env::VarError::NotPresent) => parse_bounded_config_value(name, None, default, min, max),
        Err(env::VarError::NotUnicode(_)) => Err(format!("{name} must be valid UTF-8").into()),
    }
}

fn parse_bounded_config_value(name: &str, raw: Option<&str>, default: u64, min: u64, max: u64) -> Result<u64, Box<dyn std::error::Error>> {
    let Some(raw) = raw else {
        return Ok(default);
    };
    let value: u64 = raw.parse().map_err(|_| format!("{name} must be an unsigned decimal integer"))?;
    if value < min || value > max {
        return Err(format!("{name} must be between {min} and {max}").into());
    }
    Ok(value)
}

enum BotOutput {
    Line(String),
    Eof,
    ReadError(String),
}

enum BoundedLine {
    Line(Vec<u8>),
    TooLong,
    Eof,
}

fn read_line_limited<R: BufRead>(reader: &mut R, limit: usize) -> std::io::Result<BoundedLine> {
    let mut line = Vec::new();
    let mut too_long = false;
    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            if line.is_empty() && !too_long {
                return Ok(BoundedLine::Eof);
            }
            return Ok(if too_long { BoundedLine::TooLong } else { BoundedLine::Line(line) });
        }
        let newline = buffer.iter().position(|byte| *byte == b'\n');
        let chunk_len = newline.map(|index| index + 1).unwrap_or(buffer.len());
        if !too_long {
            if line.len().saturating_add(chunk_len) > limit {
                too_long = true;
            } else {
                line.extend_from_slice(&buffer[..chunk_len]);
            }
        }
        reader.consume(chunk_len);
        if newline.is_some() {
            return Ok(if too_long { BoundedLine::TooLong } else { BoundedLine::Line(line) });
        }
    }
}

fn sanitize_diagnostic(raw: &str) -> String {
    let mut output = String::new();
    for character in raw.trim_end_matches(['\r', '\n']).chars() {
        let character = if character.is_control() { ' ' } else { character };
        if character == ' ' && output.ends_with(' ') {
            continue;
        }
        output.push(character);
        if output.len() >= MAX_STDERR_LINE_BYTES {
            output.push_str("...");
            break;
        }
    }
    output.trim().to_string()
}

fn spawn_stdout_reader(stdout: ChildStdout) -> mpsc::Receiver<BotOutput> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            match read_line_limited(&mut reader, MAX_RESPONSE_BYTES) {
                Ok(BoundedLine::Line(bytes)) => match String::from_utf8(bytes) {
                    Ok(line) => {
                        if sender.send(BotOutput::Line(line)).is_err() {
                            break;
                        }
                    }
                    Err(_) => {
                        let _ = sender.send(BotOutput::ReadError("bot response was not valid UTF-8".into()));
                        break;
                    }
                },
                Ok(BoundedLine::TooLong) => {
                    let _ = sender.send(BotOutput::ReadError(format!("bot response exceeded {MAX_RESPONSE_BYTES} bytes")));
                    break;
                }
                Ok(BoundedLine::Eof) => {
                    let _ = sender.send(BotOutput::Eof);
                    break;
                }
                Err(error) => {
                    let _ = sender.send(BotOutput::ReadError(format!("bot response read failed: {error}")));
                    break;
                }
            }
        }
    });
    receiver
}

fn spawn_stderr_reader(stderr: ChildStderr, bot_id: String) {
    thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut logged_bytes = 0usize;
        loop {
            match read_line_limited(&mut reader, 4_096) {
                Ok(BoundedLine::Line(bytes)) => {
                    if logged_bytes < MAX_STDERR_LOG_BYTES {
                        let raw = String::from_utf8_lossy(&bytes);
                        let sanitized = sanitize_diagnostic(&raw);
                        if !sanitized.is_empty() {
                            eprintln!("admin-bff: bot {bot_id} stderr: {sanitized}");
                            logged_bytes += sanitized.len();
                        }
                    }
                }
                Ok(BoundedLine::TooLong) => {
                    if logged_bytes < MAX_STDERR_LOG_BYTES {
                        eprintln!("admin-bff: bot {bot_id} stderr: (line truncated)");
                        logged_bytes += 16;
                    }
                }
                Ok(BoundedLine::Eof) | Err(_) => break,
            }
        }
    });
}

fn decision_budget(turn: u64, config: BotRuntimeConfig) -> Duration {
    if turn == 1 {
        config.startup_timeout
    } else {
        config.decision_timeout
    }
}

fn decision_request_json(observation: &PlayerObservation, request_id: &str, game_id: &str, previous_hands_limit: usize) -> Value {
    let legal = &observation.legal_actions;
    let players = observation.view.players.iter().map(|player| json!({
        "id": player.id.0.to_string(),
        "seat": player.seat,
        "stack": player.stack.0.to_string(),
        "street_contribution": player.street_contribution.0.to_string(),
        "total_contribution": player.total_contribution.0.to_string(),
        "folded": player.folded,
        "all_in": player.all_in,
        "hole_cards": player.hole_cards.map(|cards| cards.iter().copied().map(card_code).collect::<Vec<_>>())
    })).collect::<Vec<_>>();
    let mut request = json!({
        "protocol_version": 1,
        "type": "decision_request",
        "request_id": request_id,
        "game_id": game_id,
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
    if previous_hands_limit > 0 {
        let start = observation.previous_hands.len().saturating_sub(previous_hands_limit);
        let previous = observation.previous_hands[start..].iter().map(previous_hand_json).collect::<Vec<_>>();
        request["previous_hands"] = json!(previous);
    }
    request
}

fn parse_decision_response(response: &Value, request_id: &str) -> Result<Action, AgentError> {
    if response.get("protocol_version").and_then(Value::as_u64) != Some(1)
        || response.get("type").and_then(Value::as_str) != Some("decision")
        || response.get("request_id").and_then(Value::as_str) != Some(request_id)
    {
        return Err(AgentError("bot response envelope mismatch".into()));
    }
    let action = response.get("action").ok_or_else(|| AgentError("missing action".into()))?;
    parse_action_value(action)
}

struct ProcessAgent {
    spec: BotSpec,
    config: BotRuntimeConfig,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout_rx: Option<mpsc::Receiver<BotOutput>>,
    turn: u64,
    game_id: Arc<AtomicU64>,
    events: broadcast::Sender<Value>,
}

impl ProcessAgent {
    fn new(spec: BotSpec, game_id: Arc<AtomicU64>, events: broadcast::Sender<Value>, config: BotRuntimeConfig) -> Self {
        Self { spec, config, child: None, stdin: None, stdout_rx: None, turn: 0, game_id, events }
    }

    fn start(&mut self) -> Result<(), AgentError> {
        if self.child.is_some() {
            return Ok(());
        }
        let mut child = Command::new(&self.spec.program)
            .args(&self.spec.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| AgentError(format!("could not launch registered bot {:?}: {}", self.spec.id, sanitize_diagnostic(&error.to_string()))))?;
        let stdin = match child.stdin.take() {
            Some(stdin) => stdin,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AgentError("bot stdin unavailable".into()));
            }
        };
        let stdout = match child.stdout.take() {
            Some(stdout) => stdout,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AgentError("bot stdout unavailable".into()));
            }
        };
        let stderr = child.stderr.take();
        self.stdin = Some(stdin);
        self.stdout_rx = Some(spawn_stdout_reader(stdout));
        self.child = Some(child);
        if let Some(stderr) = stderr {
            spawn_stderr_reader(stderr, self.spec.id.clone());
        }
        Ok(())
    }

    fn terminate(&mut self) {
        self.stdin.take();
        self.stdout_rx.take();
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn write_request(&mut self, request: &Value) -> Result<(), AgentError> {
        let input = self.stdin.as_mut().ok_or_else(|| AgentError("bot stdin unavailable".into()))?;
        serde_json::to_writer(&mut *input, request).map_err(|error| AgentError(error.to_string()))?;
        input.write_all(b"\n").and_then(|_| input.flush()).map_err(|error| AgentError(format!("bot request failed: {error}")))
    }
}

impl Drop for ProcessAgent {
    fn drop(&mut self) {
        self.terminate();
    }
}

impl PlayerAgent for ProcessAgent {
    fn choose_action(&mut self, observation: &PlayerObservation) -> Result<Action, AgentError> {
        self.start()?;
        self.turn += 1;
        let game_id = self.game_id.load(Ordering::Relaxed).to_string();
        let request_id = format!("game-{game_id}-hand-{}-turn-{}", observation.view.hand_id.0, self.turn);
        let request = decision_request_json(observation, &request_id, &game_id, self.config.previous_hands);
        if let Err(error) = self.write_request(&request) {
            self.terminate();
            return Err(error);
        }
        let timeout = decision_budget(self.turn, self.config);
        let output = {
            let receiver = self.stdout_rx.as_ref().ok_or_else(|| AgentError("bot stdout unavailable".into()))?;
            receiver.recv_timeout(timeout)
        };
        let line = match output {
            Ok(BotOutput::Line(line)) => line,
            Ok(BotOutput::Eof) => {
                let status = self.child.as_mut().and_then(|child| child.try_wait().ok()).flatten();
                self.terminate();
                return Err(AgentError(match status {
                    Some(status) => format!("bot process exited before responding ({status})"),
                    None => "bot process closed stdout before responding".into(),
                }));
            }
            Ok(BotOutput::ReadError(error)) => {
                self.terminate();
                return Err(AgentError(error));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.terminate();
                let deadline = if self.turn == 1 { "startup" } else { "decision" };
                return Err(AgentError(format!("bot {} exceeded {} ms {deadline} deadline", self.spec.id, timeout.as_millis())));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.terminate();
                return Err(AgentError("bot output reader stopped before responding".into()));
            }
        };
        let response: Value = match serde_json::from_str(&line) {
            Ok(response) => response,
            Err(error) => {
                self.terminate();
                return Err(AgentError(format!("invalid bot JSON: {error}")));
            }
        };
        let chosen = match parse_decision_response(&response, &request_id) {
            Ok(chosen) => chosen,
            Err(error) => {
                self.terminate();
                return Err(error);
            }
        };
        let action_json = match chosen {
            Action::Fold => json!({"kind": "fold"}),
            Action::Check => json!({"kind": "check"}),
            Action::Call => json!({"kind": "call"}),
            Action::AllIn => json!({"kind": "all_in"}),
            Action::Bet { total } => json!({"kind": "bet", "total": total.0.to_string()}),
            Action::RaiseTo { total } => json!({"kind": "raise_to", "total": total.0.to_string()}),
        };
        let _ = self.events.send(json!({
            "protocol_version": 1,
            "type": "game.updated",
            "game_id": game_id,
            "status": "running",
            "hand_id": observation.view.hand_id.0.to_string(),
            "actor_player_id": observation.player_id.0.to_string(),
            "action": action_json,
            "public_state": {
                "street": format!("{:?}", observation.view.street).to_lowercase(),
                "board": observation.view.board.iter().copied().map(card_code).collect::<Vec<_>>(),
                "pot": observation.view.pot.0.to_string(),
                "players": observation.view.players.iter().map(|player| json!({
                    "player_id": player.id.0.to_string(),
                    "seat": player.seat,
                    "stack": player.stack.0.to_string(),
                    "street_contribution": player.street_contribution.0.to_string(),
                    "total_contribution": player.total_contribution.0.to_string(),
                    "folded": player.folded,
                    "all_in": player.all_in
                })).collect::<Vec<_>>()
            }
        }));
        let _ = self.events.send(json!({"protocol_version": 1, "type": "games.changed", "game_id": game_id}));
        Ok(chosen)
    }
}
fn card_code(card:Card)->String{let rank=match card.rank{Rank::Two=>"2",Rank::Three=>"3",Rank::Four=>"4",Rank::Five=>"5",Rank::Six=>"6",Rank::Seven=>"7",Rank::Eight=>"8",Rank::Nine=>"9",Rank::Ten=>"T",Rank::Jack=>"J",Rank::Queen=>"Q",Rank::King=>"K",Rank::Ace=>"A"};let suit=match card.suit{Suit::Clubs=>"c",Suit::Diamonds=>"d",Suit::Hearts=>"h",Suit::Spades=>"s"};format!("{rank}{suit}")}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_game_rows_include_winners_only_when_decided() {
        let path = std::env::temp_dir().join(format!("admin-bff-winners-{}-{}.sqlite", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let path_str = path.to_string_lossy().into_owned();
        let _repository = SqliteRepository::open(&path_str).unwrap();
        {
            let connection = Connection::open(&path_str).unwrap();
            connection.execute("INSERT INTO players(id,name,created_at) VALUES(101,'Calling Station A',1),(102,'Calling Station B',1)", []).unwrap();
            connection.execute("INSERT INTO matches(status,requested_games,created_at,finished_at) VALUES('running',3,1000,NULL)", []).unwrap();
            let match_id = connection.last_insert_rowid();
            for (status, completed_hands, final_a, final_b) in [("completed", 2, 150, 50), ("completed", 2, 100, 100), ("running", 1, 120, 80)] {
                connection.execute("INSERT INTO games(status,variant,requested_hands,completed_hands,small_blind,big_blind,initial_stack,seed,created_at,finished_at,match_id) VALUES(?1,'texas_holdem',2,?2,1,2,100,42,1000,?3,?4)", params![status, completed_hands, if status == "completed" { Some(2000) } else { None }, match_id]).unwrap();
                let game_id = connection.last_insert_rowid();
                connection.execute("INSERT INTO game_players(game_id,player_id,seat,starting_stack,final_stack,chip_delta) VALUES(?1,101,0,100,?2,?2-100),(?1,102,1,100,?3,?3-100)", params![game_id, final_a, final_b]).unwrap();
            }
        }
        let listed = list_matches(&path_str, &json!({})).unwrap();
        let games = listed["matches"][0]["games"].as_array().unwrap();
        assert_eq!(games[0]["small_blind"], json!("1"));
        assert_eq!(games[0]["big_blind"], json!("2"));
        assert_eq!(games[0]["winners"], json!([{"player_id":"101","name":"Calling Station A"}]));
        assert_eq!(games[1]["winners"], json!([{"player_id":"101","name":"Calling Station A"},{"player_id":"102","name":"Calling Station B"}]));
        assert_eq!(games[2]["winners"], json!([]));
        let fetched = get_match(&path_str, &json!({"match_id":listed["matches"][0]["match_id"]})).unwrap();
        assert_eq!(fetched["match"]["games"], listed["matches"][0]["games"]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn bots_directory_lists_descriptions_and_reports_bot_records() {
        let path = temp_store("bots-directory");
        let (events, _) = broadcast::channel(16);
        let state = AppState {
            db_path: path.clone(),
            bots: Arc::new(vec![
                BotSpec { id: "bot-a".into(), name: "Bot A".into(), player_id: 101, program: "/bin/bot".into(), args: vec![], description: "  Checks and calls.  ".into() },
                BotSpec { id: "bot-b".into(), name: "Bot B".into(), player_id: 102, program: "/bin/bot".into(), args: vec![], description: String::new() },
            ]),
            events,
            bot_config: BotRuntimeConfig { decision_timeout: Duration::from_millis(1000), startup_timeout: Duration::from_millis(1000), previous_hands: 0 },
            play_sessions: Arc::new(Mutex::new(HashMap::new())),
        };
        {
            let connection = Connection::open(&path).unwrap();
            connection.execute("INSERT INTO players(id,name,created_at) VALUES(101,'Bot A',1),(102,'Bot B',1),(103,'Bot C',1)", []).unwrap();
            let scenarios = [
                (1, "completed", 100, Some((150, 50))),
                (2, "stopped", 200, Some((100, 100))),
                (3, "running", 300, None),
                (4, "completed", 400, Some((40, 160))),
                (5, "failed", 500, None),
                (6, "completed", 600, Some((170, 30))),
            ];
            for (match_id, status, created_at, finals) in scenarios {
                let finished_at = (status == "completed" || status == "stopped").then_some(created_at + 50);
                connection.execute("INSERT INTO matches(id,status,requested_games,created_at,finished_at) VALUES(?1,?2,1,?3,?4)", params![match_id, status, created_at, finished_at]).unwrap();
                connection.execute("INSERT INTO games(status,variant,requested_hands,completed_hands,small_blind,big_blind,initial_stack,seed,created_at,finished_at,match_id) VALUES(?1,'texas_holdem',1,0,1,2,100,42,?2,?3,?4)", params![status, created_at, finished_at, match_id]).unwrap();
                let game_id = connection.last_insert_rowid();
                match finals {
                    Some((a, b)) => connection.execute("INSERT INTO game_players(game_id,player_id,seat,starting_stack,final_stack,chip_delta) VALUES(?1,101,0,100,?2,?2-100),(?1,102,1,100,?3,?3-100)", params![game_id, a, b]).unwrap(),
                    None => connection.execute("INSERT INTO game_players(game_id,player_id,seat,starting_stack) VALUES(?1,101,0,100),(?1,102,1,100)", [game_id]).unwrap(),
                };
            }
            connection.execute("INSERT INTO matches(id,status,requested_games,created_at,finished_at) VALUES(7,'completed',1,700,750)", []).unwrap();
            connection.execute("INSERT INTO games(status,variant,requested_hands,completed_hands,small_blind,big_blind,initial_stack,seed,created_at,finished_at,match_id) VALUES('completed','texas_holdem',1,1,1,2,100,42,700,750,7)", []).unwrap();
            let game_id = connection.last_insert_rowid();
            connection.execute("INSERT INTO game_players(game_id,player_id,seat,starting_stack,final_stack,chip_delta) VALUES(?1,102,0,100,150,50),(?1,103,1,100,50,-50)", [game_id]).unwrap();
        }

        let listed = list_bots(&state);
        assert_eq!(listed["bots"][0]["description"], json!("Checks and calls."));
        assert_eq!(listed["bots"][1]["description"], json!(""));
        assert!(listed["bots"][0]["bot_type"].as_str().is_some());

        let detail = get_bot(&state, &json!({"bot_id":"bot-a"})).unwrap();
        assert_eq!(detail["bot"], listed["bots"][0]);
        assert_eq!(detail["stats"], json!({"games":6,"wins":3}));
        let recent = detail["recent_matches"].as_array().unwrap();
        assert_eq!(recent.len(), 5);
        let ids: Vec<&str> = recent.iter().map(|entry| entry["match_id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["6", "5", "4", "3", "2"]);
        assert_eq!(recent[0]["games"], json!(1));
        assert_eq!(recent[0]["wins"], json!(1));
        assert_eq!(recent[1]["wins"], json!(0));
        assert_eq!(recent[3]["status"], json!("running"));
        assert_eq!(recent[4]["status"], json!("stopped"));
        assert_eq!(recent[4]["wins"], json!(1));

        let other = get_bot(&state, &json!({"bot_id":"bot-b"})).unwrap();
        assert_eq!(other["stats"], json!({"games":7,"wins":3}));
        assert_eq!(other["recent_matches"][0]["match_id"], json!("7"));
        assert_eq!(get_bot(&state, &json!({"bot_id":"missing"})).unwrap_err().0, "unknown_bot");
        assert_eq!(get_bot(&state, &json!({})).unwrap_err().0, "invalid_request");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn match_rows_list_every_player_in_the_match_once() {
        let path = std::env::temp_dir().join(format!("admin-bff-match-players-{}-{}.sqlite", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let path_str = path.to_string_lossy().into_owned();
        let _repository = SqliteRepository::open(&path_str).unwrap();
        {
            let connection = Connection::open(&path_str).unwrap();
            connection.execute("INSERT INTO players(id,name,created_at) VALUES(101,'Calling Station A',1),(102,'Calling Station B',1),(103,'Calling Station C',1)", []).unwrap();
            connection.execute("INSERT INTO matches(status,requested_games,created_at,finished_at) VALUES('running',2,1000,NULL)", []).unwrap();
            let match_id = connection.last_insert_rowid();
            connection.execute("INSERT INTO games(status,variant,requested_hands,completed_hands,small_blind,big_blind,initial_stack,seed,created_at,finished_at,match_id) VALUES('completed','texas_holdem',1,1,1,2,100,42,1000,2000,?1)", [match_id]).unwrap();
            let completed_game = connection.last_insert_rowid();
            connection.execute("INSERT INTO game_players(game_id,player_id,seat,starting_stack,final_stack,chip_delta) VALUES(?1,101,0,100,150,50),(?1,102,1,100,50,-50)", [completed_game]).unwrap();
            connection.execute("INSERT INTO games(status,variant,requested_hands,completed_hands,small_blind,big_blind,initial_stack,seed,created_at,finished_at,match_id) VALUES('running','texas_holdem',1,0,1,2,100,43,1000,NULL,?1)", [match_id]).unwrap();
            let running_game = connection.last_insert_rowid();
            connection.execute("INSERT INTO game_players(game_id,player_id,seat,starting_stack) VALUES(?1,101,0,100),(?1,103,2,100)", [running_game]).unwrap();
        }
        let expected_players = json!([
            {"player_id":"101","name":"Calling Station A"},
            {"player_id":"102","name":"Calling Station B"},
            {"player_id":"103","name":"Calling Station C"},
        ]);
        let listed = list_matches(&path_str, &json!({})).unwrap();
        assert_eq!(listed["matches"][0]["players"], expected_players);
        let match_id = listed["matches"][0]["match_id"].as_str().unwrap();
        let fetched = get_match(&path_str, &json!({"match_id":match_id})).unwrap();
        assert_eq!(fetched["match"]["players"], expected_players);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn backfills_legacy_games_into_single_game_matches() {
        let path = std::env::temp_dir().join(format!("admin-bff-legacy-{}-{}.sqlite", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let path_str = path.to_string_lossy().into_owned();
        let _repository = SqliteRepository::open(&path_str).unwrap();
        {
            let connection = Connection::open(&path_str).unwrap();
            connection.execute("INSERT INTO games(status,variant,requested_hands,small_blind,big_blind,initial_stack,seed,created_at,finished_at) VALUES('completed','texas_holdem',2,1,2,100,42,1000,2000)", []).unwrap();
        }
        backfill_legacy_matches(&path_str).unwrap();
        backfill_legacy_matches(&path_str).unwrap();
        let connection = Connection::open(&path_str).unwrap();
        let legacy_match_id: i64 = connection.query_row("SELECT match_id FROM games WHERE id=1", [], |row| row.get(0)).unwrap();
        let (status, requested_games, created_at, finished_at): (String, i64, i64, Option<i64>) = connection.query_row("SELECT status,requested_games,created_at,finished_at FROM matches WHERE id=?1", [legacy_match_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))).unwrap();
        let total_matches: i64 = connection.query_row("SELECT COUNT(*) FROM matches", [], |row| row.get(0)).unwrap();
        let listed = list_matches(&path_str, &json!({})).unwrap();
        assert_eq!(status, "completed");
        assert_eq!(requested_games, 1);
        assert_eq!(created_at, 1000);
        assert_eq!(finished_at, Some(2000));
        assert_eq!(total_matches, 1);
        assert_eq!(listed["matches"][0]["match_id"], json!(legacy_match_id.to_string()));
        assert_eq!(listed["matches"][0]["games"][0]["game_id"], json!("1"));
        drop(connection);
        let _ = std::fs::remove_file(&path);
    }

    use matcher::{
        HandContext, PreviousHandSummary, PublicAction, PublicActionKind, PublicPlayerStack,
    };
    use poker_core::{HandId, LegalActions, PlayerView, PotAward, PublicView, Street};

    fn sample_observation() -> PlayerObservation {
        let players = vec![
            PlayerView {
                id: PlayerId(101),
                seat: 1,
                stack: Chips(90),
                street_contribution: Chips(10),
                total_contribution: Chips(20),
                folded: false,
                all_in: false,
                hole_cards: Some([
                    Card::new(Rank::Ace, Suit::Spades),
                    Card::new(Rank::King, Suit::Hearts),
                ]),
            },
            PlayerView {
                id: PlayerId(202),
                seat: 2,
                stack: Chips(80),
                street_contribution: Chips(0),
                total_contribution: Chips(10),
                folded: false,
                all_in: false,
                hole_cards: None,
            },
            PlayerView {
                id: PlayerId(303),
                seat: 3,
                stack: Chips(80),
                street_contribution: Chips(0),
                total_contribution: Chips(10),
                folded: false,
                all_in: false,
                hole_cards: None,
            },
        ];
        let view = PublicView {
            hand_id: HandId(4),
            street: Street::Flop,
            board: vec![
                Card::new(Rank::Two, Suit::Clubs),
                Card::new(Rank::Seven, Suit::Diamonds),
                Card::new(Rank::Jack, Suit::Hearts),
            ],
            actor: Some(PlayerId(101)),
            pot: Chips(40),
            players,
        };
        let starting_stacks = vec![
            PublicPlayerStack {
                player_id: PlayerId(101),
                seat: 1,
                stack: Chips(100),
            },
            PublicPlayerStack {
                player_id: PlayerId(202),
                seat: 2,
                stack: Chips(100),
            },
            PublicPlayerStack {
                player_id: PlayerId(303),
                seat: 3,
                stack: Chips(100),
            },
        ];
        let hand = HandContext {
            hand_number: 4,
            hand_id: HandId(4),
            button_player_id: PlayerId(202),
            small_blind: Chips(1),
            big_blind: Chips(2),
            starting_stacks: starting_stacks.clone(),
            actions: vec![
                PublicAction {
                    street: Street::Preflop,
                    player_id: PlayerId(202),
                    kind: PublicActionKind::PostSmallBlind,
                    total: Chips(1),
                },
                PublicAction {
                    street: Street::Preflop,
                    player_id: PlayerId(303),
                    kind: PublicActionKind::PostBigBlind,
                    total: Chips(2),
                },
                PublicAction {
                    street: Street::Preflop,
                    player_id: PlayerId(101),
                    kind: PublicActionKind::RaiseTo,
                    total: Chips(10),
                },
                PublicAction {
                    street: Street::Flop,
                    player_id: PlayerId(101),
                    kind: PublicActionKind::Bet,
                    total: Chips(10),
                },
            ],
        };
        let previous_hands = (1..=3)
            .map(|number| PreviousHandSummary {
                hand_number: number,
                hand_id: HandId(number as u64),
                button_player_id: PlayerId(101 + number as u64 % 3),
                small_blind: Chips(1),
                big_blind: Chips(2),
                starting_stacks: starting_stacks.clone(),
                board: vec![
                    Card::new(Rank::Two, Suit::Clubs),
                    Card::new(Rank::Seven, Suit::Diamonds),
                    Card::new(Rank::Jack, Suit::Hearts),
                    Card::new(Rank::Ten, Suit::Diamonds),
                    Card::new(Rank::Nine, Suit::Spades),
                ],
                actions: vec![
                    PublicAction {
                        street: Street::Preflop,
                        player_id: PlayerId(202),
                        kind: PublicActionKind::PostSmallBlind,
                        total: Chips(1),
                    },
                    PublicAction {
                        street: Street::Preflop,
                        player_id: PlayerId(303),
                        kind: PublicActionKind::PostBigBlind,
                        total: Chips(2),
                    },
                    PublicAction {
                        street: Street::Preflop,
                        player_id: PlayerId(101),
                        kind: PublicActionKind::Fold,
                        total: Chips(0),
                    },
                ],
                awards: vec![PotAward {
                    amount: Chips(3),
                    winners: vec![PlayerId(202)],
                }],
                final_stacks: starting_stacks.clone(),
            })
            .collect();
        PlayerObservation {
            player_id: PlayerId(101),
            view,
            legal_actions: LegalActions {
                to_call: Chips(0),
                can_fold: true,
                can_check: true,
                can_call: false,
                min_raise_to: Some(Chips(2)),
                max_raise_to: Some(Chips(90)),
            },
            hand,
            previous_hands,
        }
    }

    #[test]
    fn decision_request_serializes_hand_context_and_bounded_previous_hands() {
        let observation = sample_observation();
        let request = decision_request_json(&observation, "request-1", "9", 0);
        assert_eq!(request["protocol_version"], json!(1));
        assert_eq!(request["type"], json!("decision_request"));
        assert_eq!(request["request_id"], json!("request-1"));
        assert_eq!(request["game_id"], json!("9"));
        assert_eq!(request["hand_id"], json!("4"));
        assert_eq!(request["player_id"], json!("101"));
        assert!(request.get("previous_hands").is_none());

        let hand = &request["hand"];
        assert_eq!(hand["hand_number"], json!("4"));
        assert_eq!(hand["hand_id"], json!("4"));
        assert_eq!(hand["button_player_id"], json!("202"));
        assert_eq!(hand["small_blind"], json!("1"));
        assert_eq!(hand["big_blind"], json!("2"));
        assert_eq!(hand["starting_stacks"][0]["player_id"], json!("101"));
        assert_eq!(hand["starting_stacks"][0]["seat"], json!(1));
        assert_eq!(hand["starting_stacks"][0]["stack"], json!("100"));
        assert_eq!(
            hand["actions"],
            json!([
                {"street":"preflop","player_id":"202","kind":"post_small_blind","total":"1"},
                {"street":"preflop","player_id":"303","kind":"post_big_blind","total":"2"},
                {"street":"preflop","player_id":"101","kind":"raise_to","total":"10"},
                {"street":"flop","player_id":"101","kind":"bet","total":"10"}
            ])
        );
        assert!(!json!(hand).to_string().contains("hole_cards"));
        assert!(!json!(hand).to_string().contains("ranks"));

        let players = request["observation"]["players"].as_array().unwrap();
        assert_eq!(players[0]["id"], json!("101"));
        assert_eq!(players[0]["hole_cards"], json!(["As", "Kh"]));
        for player in &players[1..] {
            assert!(player["hole_cards"].is_null());
        }
        assert_eq!(request["observation"]["pot"], json!("40"));
        assert_eq!(request["observation"]["legal_actions"]["to_call"], json!("0"));
        assert_eq!(
            request["observation"]["legal_actions"]["max_raise_to"],
            json!("90")
        );

        let bounded = decision_request_json(&observation, "request-2", "9", 2);
        let previous = bounded["previous_hands"].as_array().unwrap();
        assert_eq!(previous.len(), 2);
        assert_eq!(previous[0]["hand_number"], json!("2"));
        assert_eq!(previous[1]["hand_number"], json!("3"));
        assert_eq!(previous[0]["starting_stacks"][0]["stack"], json!("100"));
        assert_eq!(
            previous[0]["actions"][2],
            json!({"street":"preflop","player_id":"101","kind":"fold","total":"0"})
        );
        assert_eq!(previous[0]["awards"][0]["amount"], json!("3"));
        assert_eq!(previous[0]["final_stacks"][1]["stack"], json!("100"));
        assert_eq!(previous[0]["board"].as_array().unwrap().len(), 5);
        assert!(!json!(previous).to_string().contains("hole_cards"));
        assert!(!json!(previous).to_string().contains("ranks"));

        let unbounded_but_available = decision_request_json(&observation, "request-3", "9", 10);
        assert_eq!(
            unbounded_but_available["previous_hands"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert_eq!(MAX_PREVIOUS_HANDS, 10);
        assert_eq!(DEFAULT_DECISION_TIMEOUT_MS, 10_000);
        assert_eq!(DEFAULT_STARTUP_TIMEOUT_MS, 15_000);
        let deadline_config = BotRuntimeConfig {
            decision_timeout: Duration::from_millis(DEFAULT_DECISION_TIMEOUT_MS),
            startup_timeout: Duration::from_millis(DEFAULT_STARTUP_TIMEOUT_MS),
            previous_hands: 0,
        };
        assert_eq!(decision_budget(1, deadline_config), Duration::from_millis(15_000));
        assert_eq!(decision_budget(2, deadline_config), Duration::from_millis(10_000));
    }

    #[test]
    fn stderr_diagnostic_sanitizer_removes_control_characters_and_bounds_output() {
        let sanitized = sanitize_diagnostic("line1\r\n\twarning\x07  spaced\n");
        assert_eq!(sanitized, "line1 warning spaced");
        assert!(!sanitized.contains('\n') && !sanitized.contains('\r'));
        let long = "x".repeat(MAX_STDERR_LINE_BYTES * 2);
        let sanitized = sanitize_diagnostic(&long);
        assert!(sanitized.len() <= MAX_STDERR_LINE_BYTES + 3);
        assert!(sanitized.ends_with("..."));
    }

    #[test]
    fn slow_bot_hits_configurable_startup_deadline_with_sanitized_error() {
        let (events, _) = broadcast::channel(16);
        let spec = BotSpec {
            id: "slow-test".into(),
            name: "Slow Test".into(),
            player_id: 7,
            program: "/bin/sleep".into(),
            args: vec!["5".into()],
            description: String::new(),
        };
        let config = BotRuntimeConfig {
            decision_timeout: Duration::from_millis(40),
            startup_timeout: Duration::from_millis(50),
            previous_hands: 0,
        };
        let mut agent = ProcessAgent::new(
            spec,
            Arc::new(AtomicU64::new(9)),
            events,
            config,
        );
        let started = std::time::Instant::now();
        let error = agent.choose_action(&sample_observation()).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(
            error.0.contains("exceeded 50 ms startup deadline"),
            "unexpected error: {error}"
        );
        assert!(!error.0.contains('\n') && !error.0.contains('\r'));
    }

    #[test]
    fn unlaunchable_bot_reports_sanitized_startup_failure() {
        let (events, _) = broadcast::channel(16);
        let spec = BotSpec {
            id: "missing-test".into(),
            name: "Missing Test".into(),
            player_id: 8,
            program: "/nonexistent/bot/binary".into(),
            args: Vec::new(),
            description: String::new(),
        };
        let config = BotRuntimeConfig {
            decision_timeout: Duration::from_millis(100),
            startup_timeout: Duration::from_millis(100),
            previous_hands: 0,
        };
        let mut agent = ProcessAgent::new(
            spec,
            Arc::new(AtomicU64::new(9)),
            events,
            config,
        );
        let error = agent.choose_action(&sample_observation()).unwrap_err();
        assert!(error.0.contains("could not launch registered bot"), "{error}");
        assert!(!error.0.contains('\n') && !error.0.contains('\r'));
    }

    #[test]
    fn runtime_timeout_and_history_configuration_is_validated() {
        assert_eq!(parse_bounded_config_value("TEST", None, 100, 1, 1000).unwrap(), 100);
        assert_eq!(parse_bounded_config_value("TEST", Some("250"), 100, 1, 1000).unwrap(), 250);
        for invalid in ["0", "1001", "abc", "-1", ""] {
            assert!(
                parse_bounded_config_value("TEST", Some(invalid), 100, 1, 1000).is_err(),
                "expected {invalid:?} to be rejected"
            );
        }
        assert_eq!(
            parse_bounded_config_value(
                "ADMIN_BOT_PREVIOUS_HANDS",
                Some("10"),
                0,
                0,
                MAX_PREVIOUS_HANDS as u64
            )
            .unwrap(),
            10
        );
        assert!(parse_bounded_config_value(
            "ADMIN_BOT_PREVIOUS_HANDS",
            Some("11"),
            0,
            0,
            MAX_PREVIOUS_HANDS as u64
        )
        .is_err());
    }

    fn temp_store(prefix: &str) -> String {
        let path = std::env::temp_dir().join(format!("admin-bff-{prefix}-{}-{}.sqlite", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let path_str = path.to_string_lossy().into_owned();
        SqliteRepository::open(&path_str).unwrap();
        path_str
    }

    fn insert_game_and_players(connection: &Connection, game_id: i64) {
        connection.execute("INSERT INTO players(id,name,created_at) VALUES(101,'Calling Station A',1),(102,'Calling Station B',1),(201,'Aggressive 70 A',1)", []).unwrap();
        connection.execute("INSERT INTO matches(status,requested_games,created_at,finished_at) VALUES('completed',1,1000,2000)", []).unwrap();
        let match_id = connection.last_insert_rowid();
        connection.execute("INSERT INTO games(id,status,variant,requested_hands,completed_hands,small_blind,big_blind,initial_stack,seed,created_at,finished_at,match_id) VALUES(?1,'completed','texas_holdem',10,10,1,2,100,42,1000,2000,?2)", params![game_id, match_id]).unwrap();
        connection.execute("INSERT INTO game_players(game_id,player_id,seat,starting_stack) VALUES(?1,101,0,100),(?1,102,1,100),(?1,201,2,100)", [game_id]).unwrap();
    }

    fn test_hand_uuid(game_id: i64, number: i64) -> String {
        format!("00000000-0000-4000-8000-{game_id:06}{number:06}")
    }

    fn sample_public_hand(number: u32, board: &[&str], award_winner: &str) -> String {
        let events = json!([
            {"type":"hand_started","hand_id":number.to_string(),"button":"101"},
            {"type":"blind_posted","player_id":"101","amount":"1","big":false},
            {"type":"blind_posted","player_id":"102","amount":"2","big":true},
            {"type":"cards_dealt","player_id":"101"},
            {"type":"cards_dealt","player_id":"102"},
            {"type":"action","player_id":"101","action":"call","paid":"1","total":null},
            {"type":"action","player_id":"102","action":"check","paid":"0","total":null},
            {"type":"street_advanced","street":"flop"},
            {"type":"board_dealt","cards":board},
            {"type":"pot_awarded","amount":"4","winners":[award_winner]},
            {"type":"hand_completed","hand_id":number.to_string()}
        ]);
        json!({
            "hand_number": number,
            "hand_id": number.to_string(),
            "uuid": test_hand_uuid(1, i64::from(number)),
            "button_player_id": "101",
            "events": events,
            "awards": [{"amount":"4","winners":[award_winner]}],
            "stacks": [{"player_id":"101","stack":"100"},{"player_id":"102","stack":"100"},{"player_id":"201","stack":"100"}]
        }).to_string()
    }

    fn insert_public_hand(connection: &Connection, game_id: i64, number: i64, public_json: Option<&str>) {
        connection.execute(
            "INSERT INTO hands(game_id,hand_number,core_hand_id,button_player_id,status,result_debug,event_log,public_json,uuid) VALUES(?1,?2,?2,101,'completed','legacy-debug','legacy-event-log',?3,?4)",
            params![game_id, number, public_json, test_hand_uuid(game_id, number)],
        ).unwrap();
    }

    #[test]
    fn hands_list_paginates_orders_and_omits_legacy_rows() {
        let path = temp_store("hands-list");
        let connection = Connection::open(&path).unwrap();
        insert_game_and_players(&connection, 1);
        for number in 1..=7 {
            let summary = if number == 3 { None } else { Some(sample_public_hand(number as u32, &["As","Kd","Qc"], "102")) };
            insert_public_hand(&connection, 1, number, summary.as_deref());
        }
        drop(connection);

        let all = list_hands(&path, &json!({"game_id":"1"})).unwrap();
        let numbers: Vec<i64> = all["hands"].as_array().unwrap().iter().map(|hand| hand["hand_number"].as_i64().unwrap()).collect();
        assert_eq!(numbers, vec![1, 2, 4, 5, 6, 7]);
        assert_eq!(all["has_older"], json!(false));
        assert_eq!(all["has_newer"], json!(false));
        assert_eq!(all["hands"][0]["hand_id"], json!("1"));
        assert_eq!(all["hands"][0]["uuid"], json!(test_hand_uuid(1, 1)));
        assert_eq!(all["hands"][2]["uuid"], json!(test_hand_uuid(1, 4)));
        assert_eq!(all["hands"][0]["button_player_id"], json!("101"));
        assert_eq!(all["hands"][0]["board"], json!(["As","Kd","Qc"]));
        assert_eq!(all["hands"][0]["pot"], json!("4"));
        assert_eq!(all["hands"][0]["awards"], json!([{"amount":"4","winners":["102"]}]));
        assert_eq!(all["hands"][0]["final_stacks"][0], json!({"player_id":"101","seat":0,"stack":"100"}));

        let latest = list_hands(&path, &json!({"game_id":"1","limit":2})).unwrap();
        let numbers: Vec<i64> = latest["hands"].as_array().unwrap().iter().map(|hand| hand["hand_number"].as_i64().unwrap()).collect();
        assert_eq!(numbers, vec![6, 7]);
        assert_eq!(latest["has_older"], json!(true));
        assert_eq!(latest["has_newer"], json!(false));

        let older = list_hands(&path, &json!({"game_id":"1","limit":2,"before_hand_number":6})).unwrap();
        let numbers: Vec<i64> = older["hands"].as_array().unwrap().iter().map(|hand| hand["hand_number"].as_i64().unwrap()).collect();
        assert_eq!(numbers, vec![4, 5]);
        assert_eq!(older["has_older"], json!(true));
        assert_eq!(older["has_newer"], json!(true));

        let oldest = list_hands(&path, &json!({"game_id":"1","limit":2,"before_hand_number":4})).unwrap();
        let numbers: Vec<i64> = oldest["hands"].as_array().unwrap().iter().map(|hand| hand["hand_number"].as_i64().unwrap()).collect();
        assert_eq!(numbers, vec![1, 2]);
        assert_eq!(oldest["has_older"], json!(false));
        assert_eq!(oldest["has_newer"], json!(true));

        let newer = list_hands(&path, &json!({"game_id":"1","limit":2,"after_hand_number":4})).unwrap();
        let numbers: Vec<i64> = newer["hands"].as_array().unwrap().iter().map(|hand| hand["hand_number"].as_i64().unwrap()).collect();
        assert_eq!(numbers, vec![5, 6]);
        assert_eq!(newer["has_older"], json!(true));
        assert_eq!(newer["has_newer"], json!(true));

        let clamped = list_hands(&path, &json!({"game_id":"1","limit":0})).unwrap();
        assert_eq!(clamped["hands"].as_array().unwrap().len(), 1);
        assert_eq!(clamped["hands"][0]["hand_number"], json!(7));

        insert_public_hand(&Connection::open(&path).unwrap(), 1, 8, Some(&sample_public_hand(8, &["2s","3d","4c"], "101")));
        let newer_stable = list_hands(&path, &json!({"game_id":"1","limit":2,"after_hand_number":4})).unwrap();
        let numbers: Vec<i64> = newer_stable["hands"].as_array().unwrap().iter().map(|hand| hand["hand_number"].as_i64().unwrap()).collect();
        assert_eq!(numbers, vec![5, 6]);

        assert_eq!(list_hands(&path, &json!({"game_id":"1","limit":2,"before_hand_number":-1})).unwrap_err().0, "invalid_request");
        assert_eq!(list_hands(&path, &json!({"game_id":"1","before_hand_number":1,"after_hand_number":2})).unwrap_err().0, "invalid_request");
        assert_eq!(list_hands(&path, &json!({"game_id":"1","limit":-1})).unwrap_err().0, "invalid_request");
        assert_eq!(list_hands(&path, &json!({"game_id":"1","before_hand_number":"nope"})).unwrap_err().0, "invalid_request");
        assert_eq!(list_hands(&path, &json!({})).unwrap_err().0, "invalid_request");
        assert_eq!(list_hands(&path, &json!({"game_id":"abc"})).unwrap_err().0, "invalid_request");
        assert_eq!(list_hands(&path, &json!({"game_id":"999"})).unwrap_err().0, "not_found");

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn hands_get_derives_starting_stacks_and_strips_private_fields() {
        let path = temp_store("hands-get");
        let connection = Connection::open(&path).unwrap();
        insert_game_and_players(&connection, 1);
        let public = json!({
            "hand_number": 4,
            "hand_id": "44",
            "uuid": "public-json-uuid",
            "button_player_id": "102",
            "private_debug": "secret-debug",
            "events": [
                {"type":"hand_started","hand_id":"44","button":"102"},
                {"type":"blind_posted","player_id":"101","amount":"1","big":false},
                {"type":"blind_posted","player_id":"102","amount":"2","big":true},
                {"type":"cards_dealt","player_id":"101","hole_cards":["As","Ah"],"secret":"hidden"},
                {"type":"action","player_id":"101","action":"call","paid":"10","total":null,"hole_cards":["Ks"]},
                {"type":"action","player_id":"102","action":"call","paid":"9","total":null},
                {"type":"action","player_id":"201","action":"call","paid":"11","total":null},
                {"type":"player_folded","player_id":"201","private":"secret"},
                {"type":"street_advanced","street":"flop"},
                {"type":"board_dealt","cards":["As","Kd","Qc"],"hole_cards":["2s"]},
                {"type":"unknown_future_event","private_payload":{"hole_cards":["Ah"]}},
                {"type":"player_all_in","player_id":"201"},
                {"type":"pot_awarded","amount":"33","winners":["102","201"]},
                {"type":"hand_completed","hand_id":"44"}
            ],
            "awards": [{"amount":"33","winners":["102","201"]}],
            "stacks": [
                {"player_id":"201","stack":"105"},
                {"player_id":"101","stack":"89"},
                {"player_id":"102","stack":"106"}
            ],
            "hole_cards": [
                {"player_id":"101","cards":["As","Ah"],"secret":"hidden-cards"},
                {"player_id":"102","cards":["Qs","Qh","extra"]},
                {"player_id":"201","cards":"not-an-array"},
                {"player_id":"999"}
            ]
        }).to_string();
        insert_public_hand(&connection, 1, 4, Some(&public));
        insert_public_hand(&connection, 1, 5, None);
        drop(connection);

        let fetched = get_hand(&path, &json!({"game_id":"1","hand_number":4})).unwrap();
        let hand = &fetched["hand"];
        assert_eq!(hand["hand_number"], json!(4));
        assert_eq!(hand["hand_id"], json!("44"));
        assert_eq!(hand["uuid"], json!(test_hand_uuid(1, 4)));
        assert_eq!(hand["button_player_id"], json!("102"));
        assert_eq!(hand["small_blind"], json!("1"));
        assert_eq!(hand["big_blind"], json!("2"));
        assert_eq!(hand["board"], json!(["As","Kd","Qc"]));
        assert_eq!(hand["starting_stacks"], json!([
            {"player_id":"101","seat":0,"stack":"100"},
            {"player_id":"102","seat":1,"stack":"100"},
            {"player_id":"201","seat":2,"stack":"100"}
        ]));
        assert_eq!(hand["final_stacks"], json!([
            {"player_id":"101","seat":0,"stack":"89"},
            {"player_id":"102","seat":1,"stack":"106"},
            {"player_id":"201","seat":2,"stack":"105"}
        ]));
        assert_eq!(hand["awards"], json!([{"amount":"33","winners":["102","201"]}]));
        assert_eq!(hand["hole_cards"], json!([
            {"player_id":"101","cards":["As","Ah"]},
            {"player_id":"102","cards":["Qs","Qh"]}
        ]));
        assert!(!hand["events"].to_string().contains("hole_cards"));
        let text = fetched.to_string();
        assert!(text.contains("hole_cards"));
        assert!(!text.contains("hidden-cards"));
        assert!(!text.contains("secret"));
        assert!(!text.contains("private_debug"));
        assert!(!text.contains("legacy-debug"));
        assert!(!text.contains("legacy-event-log"));
        let types: Vec<&str> = hand["events"].as_array().unwrap().iter().map(|event| event["type"].as_str().unwrap()).collect();
        assert!(types.contains(&"unknown_future_event"));
        assert_eq!(hand["events"].as_array().unwrap().iter().find(|event| event["type"] == "unknown_future_event").unwrap(), &json!({"type":"unknown_future_event"}));

        assert_eq!(get_hand(&path, &json!({"game_id":"1","hand_number":5})).unwrap_err().0, "not_found");
        assert_eq!(get_hand(&path, &json!({"game_id":"1","hand_number":999})).unwrap_err().0, "not_found");
        assert_eq!(get_hand(&path, &json!({"game_id":"999","hand_number":4})).unwrap_err().0, "not_found");
        assert_eq!(get_hand(&path, &json!({"game_id":"1"})).unwrap_err().0, "invalid_request");
        assert_eq!(get_hand(&path, &json!({"game_id":"1","hand_number":"abc"})).unwrap_err().0, "invalid_request");
        assert_eq!(get_hand(&path, &json!({"game_id":1,"hand_number":4})).unwrap_err().0, "invalid_request");

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn hands_get_recovers_hole_cards_for_legacy_rows_without_them() {
        let path = temp_store("hands-recover");
        let connection = Connection::open(&path).unwrap();
        insert_game_and_players(&connection, 1);
        insert_public_hand(&connection, 1, 4, Some(&sample_public_hand(4, &["As", "Kd", "Qc"], "102")));
        drop(connection);

        let fetched = get_hand(&path, &json!({"game_id":"1","hand_number":4})).unwrap();
        let hand = &fetched["hand"];
        let starting: Vec<(u64, u16, u64)> = hand["starting_stacks"].as_array().unwrap().iter().map(|entry| {
            (entry["player_id"].as_str().unwrap().parse::<u64>().unwrap(), entry["seat"].as_u64().unwrap() as u16, entry["stack"].as_str().unwrap().parse::<u64>().unwrap())
        }).collect();
        let expected: Vec<Value> = revealed_hole_cards(42, 4, 101, &starting).into_iter().map(|(player_id, cards)| {
            json!({"player_id": player_id.to_string(), "cards": cards.iter().copied().map(card_code).collect::<Vec<_>>()})
        }).collect();
        assert_eq!(expected.len(), 3);
        assert_eq!(hand["hole_cards"], json!(expected));
        assert!(!hand["events"].to_string().contains("hole_cards"));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn games_get_can_omit_hands_and_preserves_shell_fields() {
        let path = temp_store("games-include-hands");
        let connection = Connection::open(&path).unwrap();
        insert_game_and_players(&connection, 1);
        insert_public_hand(&connection, 1, 1, Some(&sample_public_hand(1, &[], "101")));
        drop(connection);

        let with_hands = get_game(&path, &json!({"game_id":"1"})).unwrap();
        assert_eq!(with_hands["hands"].as_array().unwrap().len(), 1);
        assert_eq!(with_hands["hands"][0]["uuid"], json!(test_hand_uuid(1, 1)));
        assert_eq!(with_hands["participants"].as_array().unwrap().len(), 3);
        assert_eq!(with_hands["partial"], json!(false));
        assert_eq!(with_hands["game"]["status"], json!("completed"));

        let without_hands = get_game(&path, &json!({"game_id":"1","include_hands":false})).unwrap();
        assert!(without_hands.get("hands").is_none());
        assert_eq!(without_hands["participants"], with_hands["participants"]);
        assert_eq!(without_hands["partial"], json!(false));
        assert_eq!(without_hands["game"], with_hands["game"]);
        assert_eq!(get_game(&path, &json!({"game_id":"1","include_hands":"no"})).unwrap_err().0, "invalid_request");

        let _ = std::fs::remove_file(&path);
    }

    fn shell_bot_spec(id: &str, name: &str, player_id: u64, script: &str) -> BotSpec {
        BotSpec {
            id: id.into(),
            name: name.into(),
            player_id,
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            description: String::new(),
        }
    }

    fn fold_bot_spec(id: &str, name: &str, player_id: u64) -> BotSpec {
        shell_bot_spec(
            id,
            name,
            player_id,
            r#"while IFS= read -r line; do id=$(printf '%s\n' "$line" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p'); printf '{"protocol_version":1,"type":"decision","request_id":"%s","action":{"kind":"fold"}}\n' "$id"; done"#,
        )
    }

    fn responsive_bot_spec(id: &str, name: &str, player_id: u64) -> BotSpec {
        shell_bot_spec(
            id,
            name,
            player_id,
            r#"while IFS= read -r line; do
  id=$(printf '%s\n' "$line" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
  if printf '%s' "$line" | grep -q '"can_check":true'; then action=check
  elif printf '%s' "$line" | grep -q '"can_call":true'; then action=call
  else action=fold; fi
  printf '{"protocol_version":1,"type":"decision","request_id":"%s","action":{"kind":"%s"}}\n' "$id" "$action"
done"#,
        )
    }
    fn play_test_state(bots: Vec<BotSpec>) -> AppState {
        let path = temp_store("play-test");
        let (events, _) = broadcast::channel(64);
        AppState {
            db_path: path,
            bots: Arc::new(bots),
            events,
            bot_config: BotRuntimeConfig { decision_timeout: Duration::from_millis(2000), startup_timeout: Duration::from_millis(2000), previous_hands: 0 },
            play_sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn wait_until(timeout_ms: u64, mut predicate: impl FnMut() -> bool) -> bool {
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_millis(timeout_ms) {
            if predicate() { return true; }
            std::thread::sleep(Duration::from_millis(10));
        }
        predicate()
    }

    fn play_session(state: &AppState, game_id: &str) -> Arc<PlaySession> {
        state.play_sessions.lock().unwrap().get(game_id).cloned().unwrap()
    }

    fn assert_active_snapshot_private(state: &Value, token: &str) {
        let text = state.to_string();
        assert!(!text.contains(token), "snapshot leaked session token");
        if state["result"].is_null() {
            for player in state["players"].as_array().unwrap() {
                assert!(player.get("hole_cards").is_none(), "active snapshot leaked a player's hole cards");
            }
        }
    }

    #[test]
    fn play_config_validation_allocates_human_and_bounds_actions() {
        let state = play_test_state(vec![
            fold_bot_spec("fold-a", "Fold A", 101),
            BotSpec { id: "fold-b".into(), name: "Fold B".into(), player_id: 101, program: "/bin/sh".into(), args: vec!["-c".into(), "exit 1".into()], description: String::new() },
            fold_bot_spec("fold-c", "Fold C", 102),
            fold_bot_spec("fold-d", "Fold D", 103),
            fold_bot_spec("fold-e", "Fold E", 104),
            fold_bot_spec("fold-f", "Fold F", 105),
        ]);
        assert_eq!(resolve_play_config(&state, &json!({})).unwrap_err().0, "invalid_request");
        assert_eq!(resolve_play_config(&state, &json!({"bot_ids": ["missing"]})).unwrap_err().0, "unknown_bot");
        assert_eq!(resolve_play_config(&state, &json!({"bot_ids": ["fold-a", "fold-a"]})).unwrap_err().0, "invalid_request");
        assert_eq!(resolve_play_config(&state, &json!({"bot_ids": ["fold-a", "fold-b"]})).unwrap_err().0, "invalid_registry");
        assert_eq!(resolve_play_config(&state, &json!({"bot_ids": ["fold-a", "fold-c", "fold-d", "fold-e", "fold-f", "fold-a"]})).unwrap_err().0, "invalid_request");
        assert_eq!(resolve_play_config(&state, &json!({"bot_ids": ["fold-a"], "initial_stack": "0"})).unwrap_err().0, "invalid_request");
        assert_eq!(resolve_play_config(&state, &json!({"bot_ids": ["fold-a"], "small_blind": "3", "big_blind": "2"})).unwrap_err().0, "invalid_request");
        assert_eq!(resolve_play_config(&state, &json!({"bot_ids": ["fold-a"], "seed": 42})).unwrap_err().0, "invalid_request");
        let (selected, config) = resolve_play_config(&state, &json!({"bot_ids": ["fold-a"], "seed": "42"})).unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(config.hands, u32::MAX);
        assert_eq!(config.initial_stack, Chips(200));
        assert_eq!(config.rules.small_blind, Chips(1));
        assert_eq!(config.rules.big_blind, Chips(2));
        assert_eq!(config.seed, 42);
        let (_, ignored_hands) = resolve_play_config(&state, &json!({"bot_ids": ["fold-a"], "hands": 2, "seed": "42"})).unwrap();
        assert_eq!(ignored_hands.hands, u32::MAX);

        let connection = Connection::open(&state.db_path).unwrap();
        connection.execute("INSERT INTO players(id,name,created_at) VALUES(1000001,'Existing Human',1)", []).unwrap();
        let allocated = allocate_human_player_id(&state.db_path, &[101, 1000002]).unwrap();
        assert_eq!(allocated, 1000003);
        assert_ne!(allocated, 1000001);
        assert_ne!(allocated, 101);
        assert_ne!(allocated, 1000002);

        let legal = LegalActions { to_call: Chips(4), can_fold: true, can_check: false, can_call: true, min_raise_to: Some(Chips(8)), max_raise_to: Some(Chips(100)) };
        assert!(parse_play_action_value(&json!({"kind": "fold"}), &legal, Chips(4), Chips(100)).is_ok());
        assert!(parse_play_action_value(&json!({"kind": "check"}), &legal, Chips(4), Chips(100)).is_err());
        assert!(parse_play_action_value(&json!({"kind": "call"}), &legal, Chips(4), Chips(100)).is_ok());
        assert!(parse_play_action_value(&json!({"kind": "raise_to", "total": "8"}), &legal, Chips(4), Chips(100)).is_ok());
        assert!(parse_play_action_value(&json!({"kind": "raise_to", "total": 8}), &legal, Chips(4), Chips(100)).is_err());
        assert!(parse_play_action_value(&json!({"kind": "raise_to", "total": "7"}), &legal, Chips(4), Chips(100)).is_err());
        assert!(parse_play_action_value(&json!({"kind": "raise_to", "total": "101"}), &legal, Chips(4), Chips(100)).is_err());
        assert!(parse_play_action_value(&json!({"kind": "bet", "total": "8"}), &legal, Chips(4), Chips(100)).is_err());
        assert!(parse_play_action_value(&json!({"kind": "all_in"}), &legal, Chips(4), Chips(100)).is_ok());
        assert!(parse_play_action_value(&json!({"kind": "all_in"}), &legal, Chips(4), Chips(101)).is_err());
        let no_raise = LegalActions { min_raise_to: None, max_raise_to: None, ..legal.clone() };
        assert!(parse_play_action_value(&json!({"kind": "all_in"}), &no_raise, Chips(4), Chips(100)).is_err());
        let opening = LegalActions { to_call: Chips(0), can_check: true, can_call: false, min_raise_to: Some(Chips(2)), max_raise_to: Some(Chips(50)), ..legal.clone() };
        assert!(parse_play_action_value(&json!({"kind": "bet", "total": "2"}), &opening, Chips(0), Chips(50)).is_ok());
        assert!(parse_play_action_value(&json!({"kind": "raise_to", "total": "2"}), &opening, Chips(0), Chips(50)).is_err());
        assert!(parse_play_action_value(&json!({"kind": "bet", "total": "abc"}), &opening, Chips(0), Chips(50)).is_err());
        let _ = std::fs::remove_file(&state.db_path);
    }

    #[test]
    fn play_session_flow_handles_turns_results_continue_leave_and_privacy() {
        let state = play_test_state(vec![responsive_bot_spec("call-a", "Call A", 101)]);
        let connection = Connection::open(&state.db_path).unwrap();
        connection.execute("INSERT INTO players(id,name,created_at) VALUES(1000001,'Existing',1)", []).unwrap();
        drop(connection);
        let created = create_play(&state, &json!({"bot_ids": ["call-a"], "initial_stack": "200", "small_blind": "1", "big_blind": "2", "seed": "42"})).unwrap();
        let game_id = created["game_id"].as_str().unwrap().to_owned();
        let token = created["token"].as_str().unwrap().to_owned();
        assert_eq!(created["accepted"], json!(true));
        assert_eq!(created["player_id"], json!("1000002"));
        assert_eq!(token.len(), 64);
        assert!(created["match_id"].is_string());
        assert!(created["play_id"].is_string());
        let session = play_session(&state, &game_id);
        assert_eq!(session.human_player_id, PlayerId(1000002));

        assert_eq!(play_subscribe(&state, &json!({"game_id": game_id, "token": "wrong"}), &tokio_mpsc::unbounded_channel().0, &mut HashMap::new()).unwrap_err().0, "forbidden");
        assert_eq!(play_subscribe(&state, &json!({"game_id": "999", "token": token}), &tokio_mpsc::unbounded_channel().0, &mut HashMap::new()).unwrap_err().0, "not_found");
        let (sender, mut receiver) = tokio_mpsc::unbounded_channel();
        let mut subscriptions = HashMap::new();
        let subscribed = play_subscribe(&state, &json!({"game_id": game_id, "token": token}), &sender, &mut subscriptions).unwrap();
        assert!(subscribed["state"].is_object());

        assert!(wait_until(5000, || {
            let snapshot = session.latest_state();
            snapshot["hand_number"] == json!("1") && !snapshot["turn"].is_null()
        }), "first human turn was not published");
        let first = session.latest_state();
        assert_active_snapshot_private(&first, &token);
        assert_eq!(first["hero"]["hole_cards"].as_array().unwrap().len(), 2);
        assert_eq!(first["players"].as_array().unwrap().len(), 2);
        assert_eq!(first["small_blind"], json!("1"));
        assert_eq!(first["big_blind"], json!("2"));
        assert_eq!(first["actions"].as_array().unwrap().len(), 2);
        let request_id = first["turn"]["request_id"].as_str().unwrap().to_owned();
        assert!(first["turn"]["legal_actions"]["can_call"].as_bool().unwrap());
        assert_eq!(first["turn"]["legal_actions"]["to_call"], json!("1"));
        assert!(!first["turn"]["legal_actions"]["can_check"].as_bool().unwrap());

        assert_eq!(play_continue(&state, &json!({"game_id": game_id, "token": token})).unwrap_err().0, "not_at_boundary");
        let invalid = play_act(&state, &json!({"game_id": game_id, "token": token, "request_id": request_id, "action": {"kind": "check"}})).unwrap_err();
        assert_eq!(invalid.0, "invalid_action");
        assert_eq!(session.latest_state()["turn"]["request_id"], json!(request_id));
        assert_eq!(play_act(&state, &json!({"game_id": game_id, "token": token, "request_id": "stale", "action": {"kind": "call"}})).unwrap_err().0, "stale_turn");
        assert_eq!(play_act(&state, &json!({"game_id": game_id, "token": token, "request_id": request_id, "action": {"kind": "call"}})).unwrap(), json!({"accepted": true}));
        let duplicate = play_act(&state, &json!({"game_id": game_id, "token": token, "request_id": request_id, "action": {"kind": "call"}})).unwrap_err();
        assert!(duplicate.0 == "stale_turn" || duplicate.0 == "no_pending_turn");

        let mut last_request = request_id.clone();
        for _ in 0..40 {
            assert!(wait_until(5000, || {
                let snapshot = session.latest_state();
                !snapshot["result"].is_null() || (!snapshot["turn"].is_null() && snapshot["turn"]["request_id"] != json!(last_request))
            }), "next play state was not published");
            let snapshot = session.latest_state();
            if !snapshot["result"].is_null() { break; }
            let turn = snapshot["turn"].clone();
            last_request = turn["request_id"].as_str().unwrap().to_owned();
            let action = if turn["legal_actions"]["can_check"].as_bool().unwrap() { json!({"kind": "check"}) } else { json!({"kind": "call"}) };
            assert_eq!(play_act(&state, &json!({"game_id": game_id, "token": token, "request_id": last_request, "action": action})).unwrap(), json!({"accepted": true}));
        }
        assert!(wait_until(5000, || {
            let snapshot = session.latest_state();
            !snapshot["result"].is_null() && snapshot["pending_next_hand"] == json!(true)
        }), "hand result was not published");
        let result_state = session.latest_state();
        assert_eq!(result_state["result"]["hand_number"], json!("1"));
        assert!(!result_state["result"]["winners"].as_array().unwrap().is_empty());
        assert!(!result_state["result"]["awards"].as_array().unwrap().is_empty());
        assert_eq!(result_state["result"]["hole_cards"].as_array().unwrap().len(), 2);
        assert!(result_state["result"]["uuid"].is_string());
        assert!(result_state["result"]["board"].is_array());

        assert_eq!(play_continue(&state, &json!({"game_id": game_id, "token": token})).unwrap(), json!({"accepted": true}));
        assert!(wait_until(5000, || {
            let snapshot = session.latest_state();
            snapshot["hand_number"] == json!("2") && !snapshot["turn"].is_null()
        }), "second hand did not start");
        let second = session.latest_state();
        assert_active_snapshot_private(&second, &token);
        assert_eq!(second["hand_number"], json!("2"));
        assert_ne!(second["turn"]["request_id"], json!(request_id));
        assert_eq!(second["hero"]["hole_cards"].as_array().unwrap().len(), 2);

        assert_eq!(play_leave(&state, &json!({"game_id": game_id, "token": token})).unwrap(), json!({"accepted": true}));
        assert!(wait_until(5000, || session.latest_state()["status"] == json!("stopped")), "leaving did not stop the game");
        assert_eq!(play_leave(&state, &json!({"game_id": game_id, "token": token})).unwrap(), json!({"accepted": true}));
        let final_state = session.latest_state();
        assert_eq!(final_state["pending_next_hand"], json!(false));
        assert!(final_state["turn"].is_null());
        assert_active_snapshot_private(&final_state, &token);

        while let Ok(message) = receiver.try_recv() {
            assert_eq!(message["type"], json!("play.updated"));
            assert_eq!(message["game_id"], json!(game_id));
            assert_active_snapshot_private(&message["state"], &token);
        }

        let game = get_game(&state.db_path, &json!({"game_id": game_id})).unwrap();
        assert_eq!(game["game"]["status"], json!("stopped"));
        assert_eq!(game["game"]["stop_reason"], json!("player_left"));
        assert_eq!(game["game"]["failure"], Value::Null);
        assert_eq!(game["game"]["completed_hands"], json!(2));
        let participants = game["participants"].as_array().unwrap();
        let humans: Vec<&Value> = participants.iter().filter(|participant| participant["is_human"] == json!(true)).collect();
        assert_eq!(humans.len(), 1);
        assert_eq!(humans[0]["name"], json!("You"));
        assert_eq!(humans[0]["player_id"], json!(session.human_player_id.0.to_string()));
        assert_eq!(participants.iter().filter(|participant| participant["is_human"] == json!(false)).count(), 1);
        let listed_hands = list_hands(&state.db_path, &json!({"game_id": game_id})).unwrap();
        assert_eq!(listed_hands["hands"].as_array().unwrap().len(), 2);
        let match_record = get_match(&state.db_path, &json!({"match_id": game["game"]["match_id"]})).unwrap();
        assert_eq!(match_record["match"]["status"], json!("stopped"));
        let names: Vec<String> = match_record["match"]["players"].as_array().unwrap().iter().map(|player| player["name"].as_str().unwrap().to_owned()).collect();
        assert!(names.contains(&"You".to_owned()));
        assert!(names.contains(&"Call A".to_owned()));
        let _ = std::fs::remove_file(&state.db_path);
    }

    #[test]
    fn play_leave_at_between_hands_gate_stops_before_next_hand() {
        let state = play_test_state(vec![fold_bot_spec("fold-a", "Fold A", 101)]);
        let created = create_play(&state, &json!({"bot_ids": ["fold-a"], "initial_stack": "200", "small_blind": "1", "big_blind": "2", "seed": "42"})).unwrap();
        let game_id = created["game_id"].as_str().unwrap().to_owned();
        let token = created["token"].as_str().unwrap().to_owned();
        let session = play_session(&state, &game_id);
        assert!(wait_until(5000, || {
            let snapshot = session.latest_state();
            snapshot["hand_number"] == json!("1") && !snapshot["turn"].is_null()
        }));
        let request_id = session.latest_state()["turn"]["request_id"].as_str().unwrap().to_owned();
        play_act(&state, &json!({"game_id": game_id, "token": token, "request_id": request_id, "action": {"kind": "call"}})).unwrap();
        assert!(wait_until(5000, || {
            let snapshot = session.latest_state();
            !snapshot["result"].is_null() && snapshot["pending_next_hand"] == json!(true)
        }));
        let result_state = session.latest_state();
        let revealed = result_state["result"]["hole_cards"].as_array().unwrap();
        assert_eq!(revealed.len(), 1, "fold-won hands must not reveal opponent hole cards");
        assert_eq!(revealed[0]["player_id"], json!(session.human_player_id.0.to_string()));
        assert_eq!(play_leave(&state, &json!({"game_id": game_id, "token": token})).unwrap(), json!({"accepted": true}));
        assert!(wait_until(5000, || session.latest_state()["status"] == json!("stopped")));
        let game = get_game(&state.db_path, &json!({"game_id": game_id})).unwrap();
        assert_eq!(game["game"]["status"], json!("stopped"));
        assert_eq!(game["game"]["stop_reason"], json!("player_left"));
        assert_eq!(game["game"]["completed_hands"], json!(1));
        assert_eq!(list_hands(&state.db_path, &json!({"game_id": game_id})).unwrap()["hands"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_file(&state.db_path);
    }

    fn tournament_standing_fixture(player_id: i64, bot_id: &str, name: &str, points2: i64) -> TournamentStanding {
        TournamentStanding {
            entry: TournamentEntrant { player_id, bot_id: bot_id.into(), name: name.into() },
            played: 0,
            wins: 0,
            losses: 0,
            draws: 0,
            byes: 0,
            points2,
            buchholz2: 0,
            net_chips: 0,
        }
    }

    #[test]
    fn swiss_pairing_assigns_byes_and_avoids_rematches() {
        let standings = vec![
            tournament_standing_fixture(1, "bot-a", "Bot A", 0),
            tournament_standing_fixture(2, "bot-b", "Bot B", 0),
            tournament_standing_fixture(3, "bot-c", "Bot C", 0),
        ];
        let empty_history = PairingHistory::default();
        let first_round = pair_swiss_round(&standings, &empty_history, 1);
        assert_eq!(first_round.len(), 2);
        assert_eq!((first_round[0].player_a, first_round[0].player_b), (1, Some(2)));
        assert_eq!((first_round[1].player_a, first_round[1].player_b), (3, None));

        let prior = vec![
            TournamentPairingRow { round_number: 1, board_number: 1, player_a_id: 1, player_b_id: Some(2), bye_player_id: None, match_id: Some(1), game_id: Some(1), status: "completed".into() },
            TournamentPairingRow { round_number: 1, board_number: 2, player_a_id: 3, player_b_id: None, bye_player_id: Some(3), match_id: None, game_id: None, status: "bye".into() },
        ];
        let history = build_pairing_history(&prior);
        let second_round = pair_swiss_round(&standings, &history, 2);
        assert_eq!(second_round.len(), 2);
        assert_eq!((second_round[0].player_a, second_round[0].player_b), (3, Some(1)));
        assert_eq!((second_round[1].player_a, second_round[1].player_b), (2, None));

        let four = vec![
            tournament_standing_fixture(1, "bot-a", "Bot A", 2),
            tournament_standing_fixture(2, "bot-b", "Bot B", 0),
            tournament_standing_fixture(3, "bot-c", "Bot C", 2),
            tournament_standing_fixture(4, "bot-d", "Bot D", 0),
        ];
        let prior_four = vec![
            TournamentPairingRow { round_number: 1, board_number: 1, player_a_id: 1, player_b_id: Some(2), bye_player_id: None, match_id: Some(1), game_id: Some(1), status: "completed".into() },
            TournamentPairingRow { round_number: 1, board_number: 2, player_a_id: 3, player_b_id: Some(4), bye_player_id: None, match_id: Some(2), game_id: Some(2), status: "completed".into() },
        ];
        let history_four = build_pairing_history(&prior_four);
        let round_two = pair_swiss_round(&four, &history_four, 2);
        assert_eq!(round_two.len(), 2);
        let mut pairs: Vec<(i64, i64)> = round_two.iter().filter_map(|matchup| matchup.player_b.map(|player_b| (matchup.player_a.min(player_b), matchup.player_a.max(player_b)))).collect();
        pairs.sort();
        let mut players: Vec<i64> = round_two.iter().flat_map(|matchup| std::iter::once(matchup.player_a).chain(matchup.player_b)).collect();
        players.sort();
        assert_eq!(players, vec![1, 2, 3, 4]);
        assert!(pairs.iter().all(|pair| *pair != (1, 2) && *pair != (3, 4)));
    }

    #[test]
    fn tournament_standings_count_wins_byes_net_chips_and_buchholz() {
        let path = temp_store("tournament-standings");
        ensure_tournament_schema(&path).unwrap();
        {
            let connection = Connection::open(&path).unwrap();
            connection.execute("INSERT INTO players(id,name,created_at) VALUES(1,'Bot A',1),(2,'Bot B',1),(3,'Bot C',1)", []).unwrap();
            connection.execute("INSERT INTO matches(status,requested_games,created_at,finished_at) VALUES('completed',1,1000,2000)", []).unwrap();
            connection.execute("INSERT INTO games(id,status,variant,requested_hands,completed_hands,small_blind,big_blind,initial_stack,seed,created_at,finished_at,match_id) VALUES(1,'completed','texas_holdem',1,1,1,2,100,42,1000,2000,1)", []).unwrap();
            connection.execute("INSERT INTO game_players(game_id,player_id,seat,starting_stack,final_stack,chip_delta) VALUES(1,1,0,100,150,50),(1,2,1,100,50,-50)", []).unwrap();
        }
        let connection = Connection::open(&path).unwrap();
        let entrants = vec![
            TournamentEntrant { player_id: 1, bot_id: "bot-a".into(), name: "Bot A".into() },
            TournamentEntrant { player_id: 2, bot_id: "bot-b".into(), name: "Bot B".into() },
            TournamentEntrant { player_id: 3, bot_id: "bot-c".into(), name: "Bot C".into() },
        ];
        let pairings = vec![
            TournamentPairingRow { round_number: 1, board_number: 1, player_a_id: 1, player_b_id: Some(2), bye_player_id: None, match_id: Some(1), game_id: Some(1), status: "completed".into() },
            TournamentPairingRow { round_number: 1, board_number: 2, player_a_id: 3, player_b_id: None, bye_player_id: Some(3), match_id: None, game_id: None, status: "bye".into() },
        ];
        let standings = calculate_tournament_standings(&connection, &entrants, &pairings).unwrap();
        assert_eq!(standings.iter().map(|standing| standing.entry.player_id).collect::<Vec<_>>(), vec![1, 3, 2]);
        assert_eq!((standings[0].points2, standings[0].wins, standings[0].played, standings[0].net_chips), (2, 1, 1, 50));
        assert_eq!((standings[1].points2, standings[1].byes, standings[1].played), (2, 1, 0));
        assert_eq!((standings[2].points2, standings[2].losses, standings[2].played, standings[2].net_chips, standings[2].buchholz2), (0, 1, 1, -50, 2));
        drop(connection);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn tournament_creation_validates_field_and_format() {
        let path = temp_store("tournament-validation");
        ensure_tournament_schema(&path).unwrap();
        let (events, _) = broadcast::channel(16);
        let state = AppState {
            db_path: path.clone(),
            bots: Arc::new(vec![
                BotSpec { id: "bot-a".into(), name: "Bot A".into(), player_id: 101, program: "/bin/bot".into(), args: vec![], description: String::new() },
                BotSpec { id: "bot-b".into(), name: "Bot B".into(), player_id: 102, program: "/bin/bot".into(), args: vec![], description: String::new() },
            ]),
            events,
            bot_config: BotRuntimeConfig { decision_timeout: Duration::from_millis(1000), startup_timeout: Duration::from_millis(1000), previous_hands: 0 },
            play_sessions: Arc::new(Mutex::new(HashMap::new())),
        };
        assert_eq!(create_tournament(&state, &json!({"bot_ids": ["bot-a"]})).unwrap_err().1, "At least two bots are required to start a tournament.");
        assert_eq!(create_tournament(&state, &json!({"format": "knockout"})).unwrap_err().1, "Only Swiss tournaments are supported right now.");
        assert_eq!(create_tournament(&state, &json!({"rounds": 0})).unwrap_err().1, "rounds must be a whole number from 1 to 100.");
        let _ = std::fs::remove_file(&path);
    }
}
