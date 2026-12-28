//! Postflop bounded depth-limited EV search.
//!
//! Candidate legal actions are evaluated against Monte Carlo equity sampled
//! from Bayesian opponent ranges, with a bounded opponent-response model
//! (fold/call/raise probabilities from public profiles) and a mixed-strategy
//! selection over near-optimal actions. Time and simulation counts are
//! bounded; malformed or missing state falls back to an explicit legal action.

use poker_core::Street;
use std::time::Instant;

use crate::actions::{make_raise, prefer_fold, round_chips};
use crate::config::Config;
use crate::equity::{equity_vs_ranges, WeightedRange};
use crate::hand_info::{self, DrawInfo, PostflopInfo};
use crate::opponent::{OpponentModel, Profile};
use crate::position::{infer_layout, PositionInfo};
use crate::protocol::{DecisionAction, Observation};
use crate::ranges::build_opponent_range;
use crate::rng::Rng;

#[derive(Clone, Debug)]
struct LiveOpponent {
    station: f64,
    overfold: f64,
    facing_call_adjust: f64,
    bluff_attract: f64,
    fold_resistance: f64,
}

#[derive(Clone, Debug)]
struct TableRead {
    station: f64,
    overfold: f64,
    facing_call_adjust: f64,
    bluff_attract: f64,
}

impl TableRead {
    fn from(opponents: &[LiveOpponent]) -> Self {
        if opponents.is_empty() {
            return Self {
                station: 0.0,
                overfold: 0.0,
                facing_call_adjust: 0.0,
                bluff_attract: 0.0,
            };
        }
        let n = opponents.len() as f64;
        Self {
            station: opponents.iter().map(|o| o.station).sum::<f64>() / n,
            overfold: opponents.iter().map(|o| o.overfold).sum::<f64>() / n,
            facing_call_adjust: opponents.iter().map(|o| o.facing_call_adjust).sum::<f64>() / n,
            bluff_attract: opponents.iter().map(|o| o.bluff_attract).sum::<f64>() / n,
        }
    }
}

#[derive(Clone, Debug)]
struct Candidate {
    action: DecisionAction,
    ev: f64,
}

fn fold_probability(
    profile: &Profile,
    size_ratio: f64,
    our_equity: f64,
    street: Street,
    is_raise: bool,
    exploit: f64,
) -> f64 {
    let base = profile.fold_to_bet();
    let neutral = 0.42;
    let adjusted_base = neutral + (base - neutral) * exploit;
    let size_sensitivity = 0.10 + 0.16 * (base - 0.42).max(0.0);
    let mut fold = adjusted_base + size_sensitivity * (size_ratio - 0.5).clamp(-0.8, 1.5)
        - if is_raise { 0.12 } else { 0.0 };
    if street == Street::River {
        fold += 0.02;
    }
    // Stronger hands beat more of their range, so their continuing range is
    // weaker; weak bluffs run into stronger calling ranges.
    fold *= 0.78 + 0.42 * our_equity.clamp(0.0, 1.0);
    fold.clamp(0.03, 0.90)
}

fn raise_hazard(profile: &Profile, our_equity: f64, size_ratio: f64, exploit: f64) -> f64 {
    let aggr = profile.aggression_score();
    let base = (0.03 + 0.10 * aggr * exploit) * (0.65 + 0.9 * (1.0 - our_equity));
    let size_bonus = 0.03 * (size_ratio - 0.5).max(0.0);
    (base + size_bonus).clamp(0.0, 0.22)
}

fn is_bluff_hand(info: &PostflopInfo, equity: f64, street: Street) -> bool {
    if info.draws.strong() {
        return false;
    }
    let weak_showdown = info.made_strength < 0.42 && equity < 0.46;
    let river_air =
        street == Street::River && info.category == poker_core::Category::HighCard && equity < 0.58;
    weak_showdown || river_air
}

fn bluff_frequency(read: &TableRead, draws: DrawInfo, street: Street, exploit: f64) -> f64 {
    let mut frequency = 0.18;
    frequency += 0.35 * read.overfold * exploit;
    frequency -= 0.55 * read.station * exploit;
    frequency += 0.10 * read.bluff_attract;
    if draws.strong() {
        frequency += 0.25;
    } else if draws.any() {
        frequency += 0.10;
    }
    if street == Street::River {
        frequency -= 0.04;
    }
    frequency.clamp(0.02, 0.75)
}

fn realization(street: Street, in_position: bool, info: &PostflopInfo) -> f64 {
    if street == Street::River {
        return 1.0;
    }
    let base = if in_position { 1.01 } else { 0.95 };
    if info.draws.strong() && !in_position {
        base - 0.01
    } else {
        base
    }
}

fn evaluate_bet_ev(
    pot: f64,
    own_extra: f64,
    to_call: f64,
    equities: &[f64],
    profiles: &[Profile],
    fold_resistances: &[f64],
    _read: &TableRead,
    street: Street,
    is_raise: bool,
    exploit: f64,
) -> f64 {
    if profiles.is_empty() || own_extra <= 0.0 {
        return f64::NEG_INFINITY;
    }
    let opponent_call_extra = if is_raise {
        (own_extra - to_call).max(0.0)
    } else {
        own_extra
    };
    let size_ratio = if pot > 0.0 {
        if is_raise {
            opponent_call_extra / pot
        } else {
            own_extra / pot
        }
    } else {
        0.0
    };
    let mut all_fold = 1.0;
    let mut expected_callers = 0.0;
    let mut hazard_sum = 0.0;
    for (index, profile) in profiles.iter().enumerate() {
        let equity = equities.get(index).copied().unwrap_or(0.5);
        let resistance = fold_resistances.get(index).copied().unwrap_or(1.0);
        let fold = (fold_probability(profile, size_ratio, equity, street, is_raise, exploit)
            * resistance)
            .clamp(0.015, 0.90);
        all_fold *= fold;
        expected_callers += 1.0 - fold;
        hazard_sum += raise_hazard(profile, equity, size_ratio, exploit);
    }
    let continue_prob = (1.0 - all_fold).clamp(0.0, 1.0);
    if continue_prob <= 1e-9 {
        return all_fold * pot;
    }
    let conditional_callers = (expected_callers / continue_prob).clamp(0.0, profiles.len() as f64);
    let avg_equity = equities.iter().copied().sum::<f64>() / equities.len().max(1) as f64;
    // Multiway equity already includes all live opponents; if some fold we use
    // the same conservative equity rather than over-crediting fold equity.
    let final_pot = pot + own_extra + opponent_call_extra * conditional_callers;
    let continue_ev = avg_equity.clamp(0.0, 1.0) * final_pot - own_extra;
    let hazard = (hazard_sum / profiles.len() as f64).clamp(0.0, 0.25);
    let penalty = continue_prob * hazard * own_extra * 0.55 * (1.0 - avg_equity).max(0.0);
    all_fold * pot + continue_prob * continue_ev - penalty
}

fn choose_mixed(candidates: &[Candidate], pot: f64, config: &Config, rng: &mut Rng) -> Candidate {
    let best_index = candidates
        .iter()
        .enumerate()
        .max_by(|a, b| {
            a.1.ev
                .partial_cmp(&b.1.ev)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(index, _)| index)
        .unwrap_or(0);
    let best = &candidates[best_index];
    let is_fold = |candidate: &Candidate| matches!(candidate.action, DecisionAction::Fold);
    if config.deterministic || candidates.len() == 1 {
        return best.clone();
    }
    // Never randomly fold a positive-EV continuation, and never randomly
    // choose a negative-EV move over folding.
    if best.ev <= 0.0 {
        if is_fold(best) {
            return best.clone();
        }
        if let Some(fold) = candidates.iter().find(|candidate| is_fold(candidate)) {
            return fold.clone();
        }
    }
    if is_fold(best) {
        return best.clone();
    }
    let best_ev = best.ev;
    let margin = (pot * 0.006).max(0.75);
    let temperature = (margin * 0.5).max(0.25);
    let mut weights = Vec::with_capacity(candidates.len());
    let mut total = 0.0;
    for candidate in candidates {
        let diff = candidate.ev - best_ev;
        let eligible = !is_fold(candidate) && diff >= -margin;
        let weight = if eligible {
            ((diff / temperature).clamp(-2.0, 0.0)).exp()
        } else {
            0.0
        };
        weights.push(weight);
        total += weight;
    }
    if total <= 0.0 {
        return best.clone();
    }
    let roll = config.roll(rng.next_f64()) * total;
    let mut cumulative = 0.0;
    for (candidate, weight) in candidates.iter().zip(weights) {
        cumulative += weight;
        if roll <= cumulative {
            return candidate.clone();
        }
    }
    best.clone()
}

pub fn decide_postflop(
    observation: &Observation,
    model: &OpponentModel,
    config: &Config,
    rng: &mut Rng,
) -> Result<DecisionAction, String> {
    let started = Instant::now();
    if matches!(observation.street, Street::Preflop) {
        return Err("postflop decision called on a preflop observation".into());
    }
    let street = observation.street;
    let layout = infer_layout(observation);
    let position: PositionInfo = layout.positions(observation, observation.own().seat);
    let own = observation.own_hole_cards;
    let info = hand_info::analyze(own, &observation.board, street)?;

    let live_ids: Vec<String> = observation
        .live_opponent_ids()
        .into_iter()
        .map(str::to_string)
        .collect();
    let mut live_opponents = Vec::with_capacity(live_ids.len());
    let mut ranges = Vec::with_capacity(live_ids.len());
    let mut continuing_ranges = Vec::with_capacity(live_ids.len());
    for id in &live_ids {
        let profile = model.profile(id);
        let history = model.history(observation, id);
        let fold_resistance = {
            let aggression_penalty: f64 = match history.postflop_aggressive.min(3) {
                0 => 1.0,
                1 => 0.62,
                2 => 0.36,
                _ => 0.24,
            };
            let call_penalty: f64 = if history.postflop_calls > 0 {
                0.82
            } else {
                1.0
            };
            (aggression_penalty * call_penalty).clamp(0.15, 1.0)
        };
        let entries = build_opponent_range(
            observation.own_hole_ids,
            &observation.board_ids,
            &history,
            &profile,
        );
        // A calling/continuing range is stronger than the current range:
        // condition on public hand strength plus draws so bet EV does not
        // credit weak hands with equity against the hands that fold.
        let continuing: Vec<(u8, u8, f64)> = entries
            .iter()
            .map(|(a, b, weight)| {
                let strength = hand_info::quick_strength([*a, *b], &observation.board_ids);
                (*a, *b, weight * (0.20 + 0.80 * strength.powf(1.15)))
            })
            .collect();
        ranges.push(WeightedRange::new(entries));
        continuing_ranges.push(WeightedRange::new(continuing));
        live_opponents.push(LiveOpponent {
            station: profile.station_score(),
            overfold: profile.overfold_score(),
            facing_call_adjust: profile.facing_bet_call_adjust(),
            bluff_attract: profile.bluff_attractiveness(),
            fold_resistance,
        });
    }
    let read = TableRead::from(&live_opponents);
    let profiles: Vec<Profile> = live_ids.iter().map(|id| model.profile(id)).collect();

    let samples = config.samples_for_street(street, live_ids.len());
    let equity_result = if ranges.is_empty() {
        crate::equity::EquityResult {
            equity: 1.0,
            samples: 0,
            wins: 0,
            ties: 0,
        }
    } else {
        equity_vs_ranges(
            observation.own_hole_ids,
            &observation.board_ids,
            &ranges,
            samples,
            rng,
        )
    };
    let equity = equity_result.equity;
    let call_equity = (equity + read.facing_call_adjust).clamp(0.0, 1.0);
    let over_budget = started.elapsed().as_millis() as u64 > config.search_ms;
    let continuing_equity = if continuing_ranges.is_empty() {
        1.0
    } else if over_budget {
        // Anytime fallback: keep the bounded primary equity and skip optional
        // refinement when the per-decision budget is already exhausted.
        equity
    } else {
        equity_vs_ranges(
            observation.own_hole_ids,
            &observation.board_ids,
            &continuing_ranges,
            (samples * 3 / 4).max(60),
            rng,
        )
        .equity
    };

    let pot = observation.pot.max(1) as f64;
    let legal = &observation.legal;
    let own_obs = observation.own();
    let own_stack = own_obs.stack as f64;
    let current_bet = observation.current_bet() as f64;
    let to_call = legal.to_call as f64;
    let actual_call = to_call.min(own_stack);
    let in_position = position.in_position;
    let realization = realization(street, in_position, &info);
    let exploit = config.exploit;

    let mut candidates: Vec<Candidate> = Vec::new();

    if legal.to_call == 0 {
        if legal.can_check {
            let eq_check = (equity * realization).clamp(0.0, 1.0);
            let position_bonus = if street != Street::River && in_position {
                0.015 * pot * equity
            } else {
                0.0
            };
            candidates.push(Candidate {
                action: DecisionAction::Check,
                ev: eq_check * pot + position_bonus,
            });
        }
    } else {
        if legal.can_fold {
            candidates.push(Candidate {
                action: DecisionAction::Fold,
                ev: 0.0,
            });
        }
        if legal.can_call {
            let eq_call = (call_equity * realization).clamp(0.0, 1.0);
            let implied = if street != Street::River && equity > 0.45 {
                let scale = if in_position { 0.09 } else { 0.055 };
                pot * scale * equity
            } else {
                0.0
            };
            let risk_premium = match street {
                Street::River => 0.020,
                Street::Turn => 0.014,
                _ => 0.007,
            } * pot;
            let ev_call = eq_call * (pot + actual_call) - actual_call + implied - risk_premium;
            candidates.push(Candidate {
                action: DecisionAction::Call,
                ev: ev_call,
            });
        }
    }

    let pure_bluff = is_bluff_hand(&info, equity, street);
    let bluff_freq = bluff_frequency(&read, info.draws, street, exploit);
    let allow_bluff = if pure_bluff {
        if legal.to_call > 0 {
            // A bluff raise must be justified by a learned over-folding read;
            // otherwise the unknown/live opponent range is too strong to
            // raise air into.
            read.overfold >= 0.18
                && read.station < 0.35
                && config.roll(rng.next_f64()) < bluff_freq * 0.75
        } else {
            config.roll(rng.next_f64()) < bluff_freq
        }
    } else {
        true
    };

    let per_opponent_equity = vec![continuing_equity; live_opponents.len()];
    let fold_resistances: Vec<f64> = live_opponents
        .iter()
        .map(|opponent| opponent.fold_resistance)
        .collect();

    let facing_bet = legal.to_call > 0;
    let raise_quality_ok = if pure_bluff {
        allow_bluff
    } else if facing_bet {
        match info.tier {
            hand_info::MadeTier::Monster | hand_info::MadeTier::Strong => true,
            hand_info::MadeTier::Good => continuing_equity >= 0.62,
            hand_info::MadeTier::Marginal | hand_info::MadeTier::Weak => {
                info.draws.strong() && continuing_equity >= 0.42
            }
        }
    } else {
        true
    };
    if legal.can_raise() && raise_quality_ok && !live_opponents.is_empty() {
        if legal.to_call == 0 {
            let max_target = own_obs.street_contribution.saturating_add(own_obs.stack);
            let mut targets: Vec<u64> = Vec::new();
            let fractions: &[f64] = &[0.33, 0.5, 0.75, 1.0];
            for fraction in fractions {
                let amount = round_chips(pot * *fraction).max(1);
                let target = own_obs.street_contribution.saturating_add(amount);
                targets.push(target);
            }
            // Include all-in when it is not an absurd overbet relative to the pot.
            if (own_stack <= pot * 2.5
                || max_target <= own_obs.street_contribution + pot as u64 * 2)
                && max_target > own_obs.street_contribution
            {
                targets.push(max_target);
            }
            targets.sort_unstable();
            targets.dedup();
            for target in targets {
                let Some(action) = make_raise(observation, target) else {
                    continue;
                };
                let actual_total = match action {
                    DecisionAction::Bet { total } => total,
                    DecisionAction::AllIn => max_target,
                    _ => continue,
                };
                let own_extra = actual_total.saturating_sub(own_obs.street_contribution) as f64;
                if own_extra <= 0.0 {
                    continue;
                }
                let ev = evaluate_bet_ev(
                    pot,
                    own_extra,
                    0.0,
                    &per_opponent_equity,
                    &profiles,
                    &fold_resistances,
                    &read,
                    street,
                    false,
                    exploit,
                );
                candidates.push(Candidate { action, ev });
            }
        } else {
            let min_target = legal.min_raise_to.unwrap_or(0);
            let max_target = legal.max_raise_to.unwrap_or(0);
            let mut targets: Vec<u64> = Vec::new();
            targets.push(min_target);
            targets.push(round_chips(current_bet * 2.5));
            targets.push(round_chips(current_bet + pot + to_call));
            if own_stack <= pot * 3.0 || (max_target as f64) <= current_bet + pot * 2.5 {
                targets.push(max_target);
            }
            targets.sort_unstable();
            targets.dedup();
            for target in targets {
                if target == 0 {
                    continue;
                }
                let Some(action) = make_raise(observation, target) else {
                    continue;
                };
                let actual_total = match action {
                    DecisionAction::RaiseTo { total } => total,
                    DecisionAction::AllIn => max_target,
                    _ => continue,
                };
                let own_extra = actual_total.saturating_sub(own_obs.street_contribution) as f64;
                if own_extra <= to_call {
                    // A raise must put in more than the call amount.
                    if own_extra <= 0.0 {
                        continue;
                    }
                }
                let ev = evaluate_bet_ev(
                    pot,
                    own_extra,
                    actual_call,
                    &per_opponent_equity,
                    &profiles,
                    &fold_resistances,
                    &read,
                    street,
                    true,
                    exploit,
                );
                candidates.push(Candidate { action, ev });
            }
        }
    }

    if candidates.is_empty() {
        return prefer_fold(observation);
    }
    let chosen = choose_mixed(&candidates, pot, config, rng);
    if config.debug {
        eprintln!(
            "pbs-1 decision hand={} street={:?} eq={:.3} pot={} to_call={} samples={} elapsed_ms={} candidates={} chosen={} ev={:.2}",
            observation.hand_id_string(),
            street,
            equity,
            observation.pot,
            observation.legal.to_call,
            equity_result.samples,
            started.elapsed().as_millis(),
            candidates.len(),
            chosen.action.kind(),
            chosen.ev
        );
    }
    observation.validate_action(chosen.action)?;
    Ok(chosen.action)
}
