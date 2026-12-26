//! Stateful decision policy for the aggressive 70% VPIP bot.
//!
//! The only state retained between requests is position metadata inferred
//! from public blind postings during the current hand. Every decision uses
//! the fresh observation supplied by Matcher.

use poker_core::Street;

use crate::config::PolicyConfig;
use crate::hand_score;
use crate::observation::{DecisionAction, Observation};
use crate::position::{
    fallback_position, infer_preflop_layout, Layout, PositionInfo, PositionRole,
};
use crate::postflop::{self, BoardTexture, DrawInfo, MadeTier, PostflopInfo};

#[derive(Clone, Debug)]
struct HandMemory {
    key: String,
    layout: Option<Layout>,
    position: Option<PositionInfo>,
}

#[derive(Clone, Debug)]
pub struct AggressiveBot {
    config: PolicyConfig,
    memory: Option<HandMemory>,
}

impl AggressiveBot {
    pub fn new(config: PolicyConfig) -> Self {
        Self {
            config,
            memory: None,
        }
    }

    pub fn config(&self) -> &PolicyConfig {
        &self.config
    }

    pub fn decide(&mut self, observation: &Observation) -> Result<DecisionAction, String> {
        self.update_memory(observation);
        let action = match observation.street {
            Street::Preflop => self.decide_preflop(observation)?,
            Street::Flop | Street::Turn | Street::River => self.decide_postflop(observation)?,
            _ => return Err("decision requested on unsupported street".into()),
        };
        observation.validate_action(action)?;
        Ok(action)
    }

    fn update_memory(&mut self, observation: &Observation) {
        let key = observation.hand_key();
        let new_hand = self
            .memory
            .as_ref()
            .map(|memory| memory.key != key)
            .unwrap_or(true);
        if new_hand {
            self.memory = Some(HandMemory {
                key,
                layout: None,
                position: None,
            });
        }
        if observation.street == Street::Preflop {
            let needs_layout = self
                .memory
                .as_ref()
                .map(|memory| memory.layout.is_none())
                .unwrap_or(true);
            if needs_layout {
                if let Some(layout) = infer_preflop_layout(&observation.players) {
                    let position = layout.positions(observation.own().seat);
                    if let Some(memory) = self.memory.as_mut() {
                        memory.layout = Some(layout);
                        memory.position = Some(position);
                    }
                }
            }
        }
    }

    fn position(&self, observation: &Observation) -> PositionInfo {
        self.memory
            .as_ref()
            .and_then(|memory| memory.position.clone())
            .unwrap_or_else(|| fallback_position(&observation.players, observation.own().seat))
    }

    fn layout(&self) -> Option<&Layout> {
        self.memory
            .as_ref()
            .and_then(|memory| memory.layout.as_ref())
    }

    fn decide_preflop(&self, observation: &Observation) -> Result<DecisionAction, String> {
        let position = self.position(observation);
        let hole = observation.own_hole_cards;
        let legal = &observation.legal;
        let top = hand_score::top_fraction(hole);
        let layout = self.layout();
        let bb = layout.map(|l| l.bb_amount).unwrap_or(2).max(1);
        let current_bet = observation.current_bet();
        let facing_raise = current_bet > bb;
        let limpers = observation
            .players
            .iter()
            .enumerate()
            .filter(|(index, player)| {
                *index != observation.own_index
                    && !player.folded
                    && layout.map(|l| player.seat != l.bb_seat).unwrap_or(true)
                    && player.street_contribution >= bb
            })
            .count();

        if facing_raise {
            if hand_score::is_premium_three_bet(hole, &self.config) {
                if legal.can_raise() {
                    let multiplier = if position.in_position {
                        self.config.sizing.three_bet_ip_mult
                    } else {
                        self.config.sizing.three_bet_oop_mult
                    };
                    let target = round_chips(current_bet as f64 * multiplier);
                    if let Some(action) = make_raise(observation, target) {
                        return Ok(action);
                    }
                }
                if legal.can_call {
                    return Ok(DecisionAction::Call);
                }
                return prefer_fold(observation);
            }
            let call_q = call_threshold_q(observation, &position, bb, &self.config);
            let dominated_offsuit = is_dominated_offsuit(hole);
            if legal.can_call && !dominated_offsuit && top <= call_q {
                return Ok(DecisionAction::Call);
            }
            return prefer_fold(observation);
        }

        let entry_q = position_target_q(&position, &self.config);
        let iso_q = (entry_q * self.config.iso_raise_target_fraction).clamp(0.05, 0.95);
        let iso_target = round_chips(
            bb as f64
                * (self.config.sizing.iso_raise_bb_base
                    + self.config.sizing.iso_raise_bb_per_limper * limpers as f64),
        );

        match position.role {
            PositionRole::BigBlind => {
                let bb_iso_q =
                    (self.config.bb_isolate_fraction * self.config.scale()).clamp(0.05, 0.95);
                if top <= bb_iso_q && legal.can_raise() {
                    if let Some(action) = make_raise(observation, iso_target) {
                        return Ok(action);
                    }
                }
                if legal.can_check {
                    return Ok(DecisionAction::Check);
                }
                if legal.can_call && top <= entry_q {
                    return Ok(DecisionAction::Call);
                }
                prefer_fold(observation)
            }
            PositionRole::SmallBlind => {
                if top <= iso_q && legal.can_raise() {
                    if let Some(action) = make_raise(observation, iso_target) {
                        return Ok(action);
                    }
                }
                if legal.can_call && top <= entry_q {
                    return Ok(DecisionAction::Call);
                }
                if legal.can_check {
                    return Ok(DecisionAction::Check);
                }
                prefer_fold(observation)
            }
            PositionRole::Early | PositionRole::Middle | PositionRole::Late => {
                if limpers == 0 {
                    if top <= entry_q {
                        if legal.can_raise() {
                            let target = round_chips(bb as f64 * self.config.sizing.open_raise_bb);
                            if let Some(action) = make_raise(observation, target) {
                                return Ok(action);
                            }
                        }
                        if legal.can_call {
                            return Ok(DecisionAction::Call);
                        }
                        if legal.can_check {
                            return Ok(DecisionAction::Check);
                        }
                    }
                    return prefer_fold(observation);
                }
                if top <= iso_q && legal.can_raise() {
                    if let Some(action) = make_raise(observation, iso_target) {
                        return Ok(action);
                    }
                }
                let limp_q = (entry_q * self.config.overlimp_target_multiplier).clamp(0.05, 0.95);
                if top <= limp_q {
                    if legal.can_call && allow_overlimp(hole, &position) {
                        return Ok(DecisionAction::Call);
                    }
                    if legal.can_check {
                        return Ok(DecisionAction::Check);
                    }
                }
                prefer_fold(observation)
            }
        }
    }

    fn decide_postflop(&self, observation: &Observation) -> Result<DecisionAction, String> {
        let position = self.position(observation);
        let hole = observation.own_hole_cards;
        let info = postflop::analyze(hole, &observation.board, observation.street)?;
        let legal = &observation.legal;
        let live = observation.live_opponents();
        let pot = observation.pot.max(1);
        let current_bet = observation.current_bet();
        let own_street = observation.own().street_contribution;

        if legal.to_call == 0 {
            let fraction = choose_bet_fraction(
                &info,
                live,
                position.in_position,
                observation.street,
                &self.config,
            );
            if let Some(fraction) = fraction {
                let amount = round_chips(pot as f64 * fraction).max(1);
                let target = own_street.saturating_add(amount);
                if let Some(action) = make_raise(observation, target) {
                    return Ok(action);
                }
            }
            if legal.can_check {
                return Ok(DecisionAction::Check);
            }
            if legal.can_call {
                return Ok(DecisionAction::Call);
            }
            return prefer_fold(observation);
        }

        let to_call = legal.to_call;
        let pot_after_call = pot.saturating_add(to_call);
        let pot_odds = to_call as f64 / pot_after_call as f64;
        let own_stack = observation.own().stack;
        let draw_ok = draw_call_ok(&info.draws, observation.street, pot_odds);
        let strong_draw = info.draws.strong();

        match info.tier {
            MadeTier::Monster => {
                if legal.can_raise() {
                    let target = current_bet.saturating_add(round_chips(
                        pot_after_call as f64 * self.config.sizing.value_raise,
                    ));
                    if let Some(action) = make_raise(observation, target) {
                        return Ok(action);
                    }
                }
                if legal.can_call {
                    return Ok(DecisionAction::Call);
                }
                prefer_fold(observation)
            }
            MadeTier::Strong => {
                if legal.can_raise()
                    && live <= 2
                    && to_call <= pot.saturating_mul(3) / 2
                    && !(observation.street == Street::River
                        && info.texture.dangerous_for_one_pair
                        && live >= 2)
                {
                    let target = current_bet.saturating_add(round_chips(
                        pot_after_call as f64 * self.config.sizing.value_raise * 0.85,
                    ));
                    if let Some(action) = make_raise(observation, target) {
                        return Ok(action);
                    }
                }
                if legal.can_call {
                    return Ok(DecisionAction::Call);
                }
                prefer_fold(observation)
            }
            MadeTier::Good => {
                if legal.can_call
                    && (good_call_ok(&info, to_call, pot, live, own_stack, position.in_position)
                        || (strong_draw && draw_ok))
                {
                    return Ok(DecisionAction::Call);
                }
                prefer_fold(observation)
            }
            MadeTier::Marginal => {
                if legal.can_call
                    && ((live <= 1
                        && !info.texture.dangerous_for_one_pair
                        && to_call as f64 <= pot as f64 * 0.30)
                        || (info.draws.any() && draw_ok))
                {
                    return Ok(DecisionAction::Call);
                }
                prefer_fold(observation)
            }
            MadeTier::Weak => {
                if legal.can_call && info.draws.any() && draw_ok {
                    return Ok(DecisionAction::Call);
                }
                prefer_fold(observation)
            }
        }
    }
}

pub fn position_target_q(position: &PositionInfo, config: &PolicyConfig) -> f64 {
    let base = match position.role {
        PositionRole::SmallBlind => 0.90,
        PositionRole::BigBlind => 0.88,
        PositionRole::Early | PositionRole::Middle | PositionRole::Late => {
            let m = position.non_blind_count.max(1);
            let ordinal = position.ordinal.unwrap_or(1).clamp(1, m);
            let first = if m <= 4 {
                0.50
            } else {
                (0.50 - 0.02 * (m - 4) as f64).max(0.38)
            };
            let last = 0.86;
            if m <= 1 {
                last
            } else {
                first + (last - first) * (ordinal - 1) as f64 / (m - 1) as f64
            }
        }
    };
    (base * config.scale()).clamp(0.05, 0.95)
}

fn call_threshold_q(
    observation: &Observation,
    position: &PositionInfo,
    bb: u64,
    config: &PolicyConfig,
) -> f64 {
    let target = position_target_q(position, config);
    let base = match position.role {
        PositionRole::Early => target * 0.62,
        PositionRole::Middle => target * 0.72,
        PositionRole::Late => target * 0.84,
        PositionRole::SmallBlind => target * 0.82,
        PositionRole::BigBlind => target * 0.90,
    };
    let to_call = observation.legal.to_call;
    let pot = observation.pot.max(1);
    let pot_odds = to_call as f64 / pot.saturating_add(to_call) as f64;
    let mut adjusted = base;
    if pot_odds <= 0.15 {
        adjusted += 0.12;
    } else if pot_odds <= 0.22 {
        adjusted += 0.06;
    } else if pot_odds >= 0.42 {
        adjusted -= 0.14;
    } else if pot_odds >= 0.33 {
        adjusted -= 0.08;
    }
    let own_stack = observation.own().stack;
    let min_opponent_stack = observation
        .players
        .iter()
        .enumerate()
        .filter(|(index, player)| *index != observation.own_index && !player.folded)
        .map(|(_, player)| player.stack)
        .min()
        .unwrap_or(own_stack);
    let effective = own_stack.min(min_opponent_stack);
    if effective <= bb.saturating_mul(12) {
        adjusted -= 0.10;
    } else if effective <= bb.saturating_mul(25) {
        adjusted -= 0.04;
    }
    adjusted.clamp(0.04, 0.94)
}

fn is_dominated_offsuit(hole: [poker_core::Card; 2]) -> bool {
    if hand_score::is_pair(hole) || hand_score::is_suited(hole) {
        return false;
    }
    let (_, low) = hand_score::sorted_ranks(hole);
    low <= 8
}

fn allow_overlimp(hole: [poker_core::Card; 2], position: &PositionInfo) -> bool {
    if hand_score::is_pair(hole) || hand_score::is_suited(hole) {
        return true;
    }
    let (high, low) = hand_score::sorted_ranks(hole);
    let gap = high - low - 1;
    if position.role == PositionRole::Late {
        gap <= 4 || (high >= 10 && low >= 10) || high == 14
    } else {
        gap <= 2 || (high >= 13 && low >= 9) || (high == 14 && low >= 5)
    }
}

fn choose_bet_fraction(
    info: &PostflopInfo,
    live: usize,
    in_position: bool,
    street: Street,
    config: &PolicyConfig,
) -> Option<f64> {
    let sizing = &config.sizing;
    match info.tier {
        MadeTier::Monster => Some(if info.texture.wet {
            sizing.value_bet_large
        } else {
            sizing.value_bet_medium
        }),
        MadeTier::Strong => Some(if info.texture.wet {
            (sizing.value_bet_medium + sizing.value_bet_large) / 2.0
        } else {
            sizing.value_bet_medium
        }),
        MadeTier::Good => {
            if live >= 3 && !info.texture.wet {
                return None;
            }
            if info.texture.dangerous_for_one_pair && matches!(street, Street::Turn | Street::River)
            {
                return None;
            }
            if info.texture.wet || live >= 2 {
                Some(sizing.protection_bet)
            } else {
                Some(sizing.value_bet_small)
            }
        }
        MadeTier::Marginal | MadeTier::Weak => {
            let semibluff_spot = live == 1
                && matches!(street, Street::Flop | Street::Turn)
                && info.draws.strong()
                && (in_position || info.draws.combo_draw || info.texture.wet);
            if semibluff_spot {
                Some(sizing.semi_bluff_bet)
            } else {
                None
            }
        }
    }
}

fn good_call_ok(
    info: &PostflopInfo,
    to_call: u64,
    pot: u64,
    live: usize,
    own_stack: u64,
    in_position: bool,
) -> bool {
    let price = to_call as f64 / pot as f64;
    let texture: BoardTexture = info.texture;
    let max_price = if texture.dangerous_for_one_pair {
        if live <= 1 {
            if in_position {
                0.55
            } else {
                0.45
            }
        } else {
            0.35
        }
    } else if live <= 1 {
        if in_position {
            0.85
        } else {
            0.75
        }
    } else if live == 2 {
        0.60
    } else {
        0.40
    };
    if price > max_price {
        return false;
    }
    if texture.dangerous_for_one_pair && to_call.saturating_mul(2) >= own_stack {
        return false;
    }
    true
}

fn draw_call_ok(draws: &DrawInfo, street: Street, pot_odds: f64) -> bool {
    if !draws.any() {
        return false;
    }
    let limit = if draws.combo_draw {
        match street {
            Street::Flop => 0.40,
            Street::Turn => 0.28,
            _ => 0.0,
        }
    } else if draws.flush_draw || draws.open_ended {
        match street {
            Street::Flop => 0.32,
            Street::Turn => 0.20,
            _ => 0.0,
        }
    } else {
        match street {
            Street::Flop => 0.15,
            Street::Turn => 0.08,
            _ => 0.0,
        }
    };
    pot_odds <= limit + 1e-9
}

fn round_chips(value: f64) -> u64 {
    if !value.is_finite() || value <= 0.0 {
        0
    } else {
        (value + 0.5).floor() as u64
    }
}

fn make_raise(observation: &Observation, target: u64) -> Option<DecisionAction> {
    let legal = &observation.legal;
    let min = legal.min_raise_to?;
    let max = legal.max_raise_to?;
    if max < min {
        return None;
    }
    let current_bet = observation.current_bet();
    let total = target.clamp(min, max);
    if current_bet == 0 {
        Some(DecisionAction::Bet { total })
    } else if total > current_bet {
        Some(DecisionAction::RaiseTo { total })
    } else {
        None
    }
}

fn prefer_fold(observation: &Observation) -> Result<DecisionAction, String> {
    if observation.legal.can_fold {
        Ok(DecisionAction::Fold)
    } else if observation.legal.can_check {
        Ok(DecisionAction::Check)
    } else if observation.legal.can_call {
        Ok(DecisionAction::Call)
    } else {
        Err("no legal action available for a fold decision".into())
    }
}
