//! Preflop mixed blueprint: position/price/stack-aware opening, isolation,
//! 3-bet/4-bet, and defense ranges with bounded opponent-read adjustments.

use poker_core::Street;

use crate::actions::{make_raise, prefer_fold, round_chips, round_to_blind};
use crate::blueprint::{
    PreflopBlueprint, NODE_BB_VS_4BET, NODE_BB_VS_LIMP, NODE_BB_VS_LIMP_3BET, NODE_BB_VS_RAISE,
    NODE_SB_OPEN, NODE_SB_VS_3BET, NODE_SB_VS_LIMP_RAISE,
};
use crate::config::Config;
use crate::opponent::{OpponentModel, Profile};
use crate::position::{big_blind_unit, infer_layout, Layout, PositionInfo, PositionRole};
use crate::protocol::{DecisionAction, Observation, PublicActionKind};
use crate::ranges::{class_index, soft_top, top_fraction_ids, HandClass};
use crate::rng::Rng;

#[derive(Clone, Debug)]
struct TableRead {
    vpip: f64,
    pfr: f64,
    overfold: f64,
    station: f64,
    aggression: f64,
    bluff_attract: f64,
    value_thin: f64,
}

impl TableRead {
    fn from_model(model: &OpponentModel, observation: &Observation, exploit: f64) -> Self {
        let live_ids = observation.live_opponent_ids();
        if live_ids.is_empty() {
            return Self {
                vpip: 0.40,
                pfr: 0.22,
                overfold: 0.0,
                station: 0.0,
                aggression: 0.0,
                bluff_attract: 0.0,
                value_thin: 0.0,
            };
        }
        let mut count = 0.0;
        let mut read = Self {
            vpip: 0.0,
            pfr: 0.0,
            overfold: 0.0,
            station: 0.0,
            aggression: 0.0,
            bluff_attract: 0.0,
            value_thin: 0.0,
        };
        for id in live_ids {
            let profile = model.profile(id);
            read.vpip += profile.vpip();
            read.pfr += profile.pfr();
            read.overfold += profile.overfold_score() * exploit;
            read.station += profile.station_score() * exploit;
            read.aggression += profile.aggression_score() * exploit;
            read.bluff_attract += profile.bluff_attractiveness() * exploit;
            read.value_thin += profile.value_thinness() * exploit;
            count += 1.0;
        }
        if count > 0.0 {
            read.vpip /= count;
            read.pfr /= count;
            read.overfold /= count;
            read.station /= count;
            read.aggression /= count;
            read.bluff_attract /= count;
            read.value_thin /= count;
        }
        read
    }
}

#[derive(Clone, Debug)]
struct PreflopState {
    layout: Layout,
    position: PositionInfo,
    bb: u64,
    current_bet: u64,
    to_call: u64,
    raise_count: u32,
    limpers: usize,
    callers: usize,
    last_raiser: Option<String>,
    effective_stack_bb: f64,
    postflop_in_position: bool,
}

fn preflop_state(observation: &Observation) -> PreflopState {
    let layout = infer_layout(observation);
    let bb = if let Some(hand) = &observation.hand {
        hand.big_blind.max(1)
    } else {
        big_blind_unit(observation)
    };
    let position = layout.positions(observation, observation.own().seat);
    let postflop_in_position = layout.postflop_in_position(observation, observation.own().seat);
    let current_bet = observation.current_bet();
    let to_call = observation.legal.to_call;
    let own_stack = observation.own().stack;
    let min_opponent_stack = observation
        .players
        .iter()
        .enumerate()
        .filter(|(index, player)| *index != observation.own_index && !player.folded)
        .map(|(_, player)| player.stack)
        .min()
        .unwrap_or(own_stack);
    let effective = own_stack.min(min_opponent_stack).max(1);
    let effective_stack_bb = effective as f64 / bb as f64;

    let mut raise_count = 0u32;
    let mut limpers = 0usize;
    let mut callers = 0usize;
    let mut last_raiser = None;

    if let Some(hand) = &observation.hand {
        let mut contrib: std::collections::HashMap<&str, u64> = std::collections::HashMap::new();
        let mut street_max = 0u64;
        for action in hand.actions.iter().filter(|a| a.street == Street::Preflop) {
            let prev = contrib.get(action.player_id.as_str()).copied().unwrap_or(0);
            let is_raise = action.kind.is_aggressive() && action.total > street_max;
            if action.kind == PublicActionKind::PostBigBlind {
                street_max = street_max.max(action.total);
                contrib.insert(action.player_id.as_str(), action.total);
                continue;
            }
            if action.kind == PublicActionKind::Call {
                if street_max <= bb {
                    limpers += 1;
                } else {
                    callers += 1;
                }
            } else if is_raise && !action.kind.is_blind() {
                raise_count += 1;
                last_raiser = Some(action.player_id.clone());
            }
            contrib.insert(action.player_id.as_str(), action.total);
            street_max = street_max.max(action.total);
            let _ = prev;
        }
    } else {
        if current_bet > bb {
            raise_count = 1;
        }
        for player in observation
            .players
            .iter()
            .enumerate()
            .filter_map(|(i, p)| (i != observation.own_index && !p.folded).then_some(p))
        {
            if player.street_contribution == bb {
                if current_bet <= bb {
                    limpers += 1;
                }
            } else if player.street_contribution == current_bet && current_bet > bb {
                last_raiser = Some(player.id.clone());
            } else if player.street_contribution > bb {
                callers += 1;
            }
        }
    }
    // If the acting player is the big blind and nobody raised, the BB's own
    // blind posting should not be counted as a limper.
    if observation.own().street_contribution == bb && current_bet <= bb && limpers > 0 {
        limpers = limpers.saturating_sub(1);
    }

    PreflopState {
        layout,
        position,
        bb,
        current_bet,
        to_call,
        raise_count,
        limpers,
        callers,
        last_raiser,
        effective_stack_bb,
        postflop_in_position,
    }
}

fn open_width(position: &PositionInfo, dealt_count: usize, read: &TableRead) -> f64 {
    let base = if dealt_count == 2 {
        if position.seat == position.button_seat {
            0.80
        } else {
            0.20
        }
    } else {
        match position.role {
            PositionRole::SmallBlind => {
                (0.44 + 0.035 * (6usize.saturating_sub(dealt_count)) as f64).clamp(0.40, 0.62)
            }
            PositionRole::BigBlind => 0.20,
            PositionRole::Early => {
                0.14 + 0.025 * (position.ordinal.unwrap_or(1).saturating_sub(1) as f64)
            }
            PositionRole::Middle => {
                0.19 + 0.025 * (position.ordinal.unwrap_or(1).saturating_sub(1) as f64)
            }
            PositionRole::Late => {
                if position.label == "BTN" {
                    0.43
                } else {
                    0.30
                }
            }
            PositionRole::Unknown => 0.18,
        }
    };
    // Steal width comes from the defender's preflop entry frequency (loose
    // defenders defend wide; tight defenders fold preflop and are attacked),
    // not from their postflop fold-to-bet rate.
    let steal_bonus = if position.role == PositionRole::SmallBlind || dealt_count == 2 {
        (0.14 * (0.58 - read.vpip) - 0.05 * read.station).clamp(-0.12, 0.10)
    } else {
        (0.08 * (0.55 - read.vpip) - 0.03 * read.station).clamp(-0.08, 0.06)
    };
    (base + steal_bonus).clamp(0.06, 0.94)
}

fn every_card_fraction(
    top: f64,
    width: f64,
    sharpness: f64,
    rng: &mut Rng,
    config: &Config,
) -> bool {
    let probability = soft_top(top, width, sharpness);
    let roll = config.roll(rng.next_f64());
    roll < probability
}

fn playable_for_limp(class: HandClass, top: f64) -> bool {
    if class.pair || class.suited || class.is_broadway() || class.high == 12 {
        return top <= 0.62;
    }
    if class.high - class.low <= 2 && class.high >= 5 && top <= 0.50 {
        return true;
    }
    false
}

fn bluff_candidate_score(class: HandClass) -> f64 {
    if class.pair {
        return 0.0;
    }
    if class.is_suited_ace() && class.low <= 4 {
        return 1.0;
    }
    if class.suited && class.high - class.low == 1 && (2..=8).contains(&class.high) {
        return 0.95;
    }
    if class.suited && class.high >= 10 && class.low >= 7 {
        return 0.75;
    }
    if class.suited && class.high == 12 && class.low <= 8 {
        return 0.55;
    }
    if !class.suited && class.high == 12 && (10..=11).contains(&class.low) {
        return 0.35;
    }
    if !class.suited && class.high == 11 && class.low == 10 {
        return 0.30;
    }
    0.0
}

pub fn decide_preflop(
    observation: &Observation,
    model: &OpponentModel,
    blueprint: Option<&PreflopBlueprint>,
    config: &Config,
    rng: &mut Rng,
) -> Result<DecisionAction, String> {
    if observation.street != Street::Preflop {
        return Err("preflop decision called on a postflop observation".into());
    }
    let state = preflop_state(observation);
    let read = TableRead::from_model(model, observation, config.exploit);
    let hole = observation.own_hole_ids;
    let class = HandClass::from_cards(hole);
    let top = top_fraction_ids(hole);
    let dealt = state.layout.dealt_count;
    let bb = state.bb;

    if let Some(blueprint) = blueprint {
        if config.blueprint_weight > 0.0 && config.roll(rng.next_f64()) < config.blueprint_weight {
            if let Some(action) =
                blueprint_action(observation, &state, class, blueprint, config, rng)
            {
                observation.validate_action(action)?;
                return Ok(action);
            }
        }
    }

    let opener_width = open_width(&state.position, dealt, &read);
    let facing_raise = state.current_bet > bb;

    if facing_raise {
        return decide_facing_raise(observation, model, config, rng, &state, &read, class, top);
    }

    let has_limpers = state.limpers > 0;

    match state.position.role {
        PositionRole::BigBlind => {
            if state.to_call == 0 && observation.legal.can_check {
                // Free option: isolate strong/playable hands, otherwise check.
                let iso_width =
                    (0.19 + 0.06 * read.overfold - 0.03 * read.station).clamp(0.08, 0.40);
                if every_card_fraction(top, iso_width, 22.0, rng, config) {
                    if let Some(action) = make_raise(
                        observation,
                        round_chips(bb as f64 * (3.0 + 0.8 * state.limpers as f64)),
                    ) {
                        return Ok(action);
                    }
                }
                return Ok(DecisionAction::Check);
            }
            // Fallback if a blind edge reports a non-zero to_call without a
            // raise; treat as a normal defend decision.
        }
        _ => {}
    }

    if has_limpers {
        let iso_width = if state.position.role == PositionRole::SmallBlind {
            (opener_width * 0.72).clamp(0.08, 0.75)
        } else {
            (opener_width * 0.68).clamp(0.08, 0.55)
        };
        if every_card_fraction(top, iso_width, 20.0, rng, config) {
            let target = round_chips(bb as f64 * (3.0 + 1.0 * state.limpers as f64));
            if let Some(action) = make_raise(observation, target) {
                return Ok(action);
            }
        }
        let limp_width = if dealt == 2 {
            0.90
        } else {
            (opener_width * 1.12).clamp(0.15, 0.58)
        };
        if playable_for_limp(class, top) && every_card_fraction(top, limp_width, 15.0, rng, config)
        {
            if observation.legal.can_call {
                return Ok(DecisionAction::Call);
            }
            if observation.legal.can_check {
                return Ok(DecisionAction::Check);
            }
        }
        return prefer_fold(observation);
    }

    // Unopened / first in.
    if every_card_fraction(top, opener_width, 22.0, rng, config) {
        let open_multiplier: f64 = if dealt == 2 {
            2.2
        } else if state.position.role == PositionRole::SmallBlind {
            3.0
        } else if state.position.role == PositionRole::Late {
            2.5
        } else {
            2.5
        };
        // Very short stacks shorten the raise slightly rather than making
        // an awkward off-menu size.
        let stack_bb = state.effective_stack_bb;
        let adjusted = if stack_bb < 15.0 {
            open_multiplier.min(stack_bb * 0.6)
        } else {
            open_multiplier
        };
        let target = round_to_blind(bb as f64 * adjusted.max(1.0), bb);
        if let Some(action) = make_raise(observation, target) {
            return Ok(action);
        }
    }

    // Small blind heads-up can limp a mixed fringe; other seats only limp
    // speculative playable hands behind no raise when opening is unavailable
    // or as a mixed alternative.
    let can_limp = observation.legal.can_call && state.position.role == PositionRole::SmallBlind;
    if can_limp {
        let limp_width = if dealt == 2 { 0.92 } else { 0.56 };
        if every_card_fraction(top, limp_width, 14.0, rng, config) {
            return Ok(DecisionAction::Call);
        }
    }
    if observation.legal.can_check {
        return Ok(DecisionAction::Check);
    }
    prefer_fold(observation)
}

#[allow(clippy::too_many_arguments)]
fn decide_facing_raise(
    observation: &Observation,
    model: &OpponentModel,
    config: &Config,
    rng: &mut Rng,
    state: &PreflopState,
    read: &TableRead,
    class: HandClass,
    top: f64,
) -> Result<DecisionAction, String> {
    let raiser_profile: Profile = state
        .last_raiser
        .as_deref()
        .map(|id| model.profile(id))
        .unwrap_or_default();
    let raiser_loose = (raiser_profile.vpip() - 0.40).clamp(-0.25, 0.35);
    let raiser_pfr = (raiser_profile.pfr() - 0.22).clamp(-0.18, 0.40);
    let exploit = config.exploit;
    let bb = state.bb;
    let to_call = state.to_call;
    let pot = observation.pot.max(1);
    let price = to_call as f64 / (pot.saturating_add(to_call)) as f64;
    let stack_bb = state.effective_stack_bb;
    let in_position = state.postflop_in_position;
    let hu = state.layout.dealt_count == 2;

    if state.raise_count >= 3 {
        // Facing a 4-bet or larger: linear value range plus deep-stack calls.
        let value_width = (0.016 + 0.006 * raiser_loose.max(0.0)) * (1.0 + 0.15 * read.station);
        let value_width = value_width.clamp(0.012, 0.032);
        if top <= value_width && observation.legal.can_raise() {
            let target = round_chips(state.current_bet as f64 * 2.4);
            if let Some(action) = make_raise(observation, target) {
                return Ok(action);
            }
        }
        let call_width = (0.040 + 0.015 * read.station + 0.02 * raiser_loose).clamp(0.02, 0.075);
        if observation.legal.can_call
            && stack_bb >= 25.0
            && every_card_fraction(top, call_width, 26.0, rng, config)
        {
            return Ok(DecisionAction::Call);
        }
        return prefer_fold(observation);
    }

    if state.raise_count == 2 {
        // Facing a 3-bet: 4-bet value + suited blockers, and a flatting range
        // that widens against frequent 3-bettors and shrinks out of position.
        let threebet_freq = raiser_profile.threebet_frequency();
        let threebet_loose = (threebet_freq - 0.12).clamp(-0.08, 0.35);
        let value_width =
            ((0.026 + 0.12 * threebet_loose + 0.012 * raiser_loose + 0.006 * read.station)
                * if in_position { 1.12 } else { 0.94 })
            .clamp(0.015, 0.10);
        let value_prob = soft_top(top, value_width, 32.0);
        let bluff_score = bluff_candidate_score(class);
        let bluff_freq = (0.34 + 0.35 * threebet_loose + 0.20 * read.overfold
            - 0.25 * read.station
            - 0.04 * exploit * raiser_aggression_delta(&raiser_profile))
        .clamp(0.05, 0.72)
            * if in_position { 1.10 } else { 0.90 };
        let bluff_prob = bluff_score * bluff_freq;
        let raise_prob = value_prob.max(bluff_prob);
        if config.roll(rng.next_f64()) < raise_prob {
            let mult = if in_position { 2.25 } else { 2.55 };
            let target = round_chips(state.current_bet as f64 * mult);
            if let Some(action) = make_raise(observation, target) {
                return Ok(action);
            }
        }
        let base_call = if hu {
            // Heads-up the opener (button) is in position postflop and must
            // defend a wide range against a light blind 3-bet.
            if state.position.seat == state.layout.button_seat {
                0.24
            } else {
                0.15
            }
        } else if in_position {
            0.11 - 0.02 * state.callers as f64
        } else if state.position.role == PositionRole::BigBlind {
            0.080
        } else {
            0.070
        };
        let price_adjust = (0.30 - price) * 0.55;
        let call_width = (base_call + price_adjust + 0.70 * threebet_loose + 0.05 * raiser_loose
            - if stack_bb < 25.0 { 0.025 } else { 0.0 })
        .clamp(0.03, 0.65);
        if observation.legal.can_call && every_card_fraction(top, call_width, 20.0, rng, config) {
            return Ok(DecisionAction::Call);
        }
        return prefer_fold(observation);
    }

    // Facing the first raise (2-bet).
    let value_width = (0.050
        + 0.12 * raiser_pfr
        + 0.05 * raiser_loose
        + 0.012 * read.station
        + if in_position { 0.006 } else { 0.0 })
    .clamp(0.032, 0.105);
    let value_prob = soft_top(top, value_width, 30.0);
    let bluff_score = bluff_candidate_score(class);
    let bluff_freq = (0.52 + 0.20 * read.overfold
        - 0.38 * read.station
        - 0.10 * exploit * raiser_aggression_delta(&raiser_profile))
    .clamp(0.04, 0.85)
        * if in_position {
            1.10
        } else if hu {
            0.95
        } else {
            0.88
        };
    let bluff_prob = bluff_score * bluff_freq;
    let raise_prob = value_prob.max(bluff_prob);
    if config.roll(rng.next_f64()) < raise_prob {
        let mult = if hu {
            if in_position {
                3.0
            } else {
                3.5
            }
        } else if in_position {
            3.0
        } else {
            3.5
        };
        let target =
            round_chips(state.current_bet as f64 * mult + bb as f64 * state.callers as f64);
        if let Some(action) = make_raise(observation, target) {
            return Ok(action);
        }
    }

    // Flatting / defending range.
    let base_call = if hu {
        if state.position.role == PositionRole::BigBlind {
            let raiser_is_button = state
                .last_raiser
                .as_deref()
                .map(|id| {
                    observation
                        .players
                        .iter()
                        .find(|p| p.id == id)
                        .map(|p| p.seat == state.layout.button_seat)
                        .unwrap_or(false)
                })
                .unwrap_or(true);
            if raiser_is_button {
                0.47
            } else {
                0.38
            }
        } else {
            0.38
        }
    } else {
        let raiser_late = state
            .last_raiser
            .as_deref()
            .and_then(|id| observation.players.iter().find(|p| p.id == id))
            .map(|p| {
                let pos = state.layout.positions(observation, p.seat);
                matches!(pos.role, PositionRole::Late | PositionRole::SmallBlind)
            })
            .unwrap_or(false);
        match state.position.role {
            PositionRole::BigBlind => {
                if raiser_late {
                    0.42
                } else {
                    0.31
                }
            }
            PositionRole::SmallBlind => 0.17,
            PositionRole::Late => {
                if raiser_late {
                    0.20
                } else {
                    0.12
                }
            }
            PositionRole::Middle => 0.10,
            PositionRole::Early => 0.075,
            PositionRole::Unknown => 0.10,
        }
    };
    let price_adjust = (0.30 - price) * 0.85;
    let loose_adjust = 0.65 * raiser_loose + 0.18 * read.station;
    let short_stack_adjust = if stack_bb < 18.0 {
        -0.055 * ((18.0 - stack_bb) / 10.0).clamp(0.0, 1.5)
    } else {
        0.0
    };
    let call_width = (base_call + price_adjust + loose_adjust + short_stack_adjust
        - 0.02 * state.callers as f64)
        .clamp(0.035, 0.78);

    // Short stacks should not call off speculative hands; pairs and strong
    // playables stay in through the linear range above.
    if observation.legal.can_call && every_card_fraction(top, call_width, 20.0, rng, config) {
        return Ok(DecisionAction::Call);
    }
    if !observation.legal.can_call && observation.legal.can_check {
        return Ok(DecisionAction::Check);
    }
    prefer_fold(observation)
}

fn raiser_aggression_delta(profile: &Profile) -> f64 {
    (profile.aggression_score() - 0.35).clamp(-0.35, 0.45)
}

fn choose_probability(probabilities: &[f64], rng: &mut Rng, config: &Config) -> usize {
    if probabilities.is_empty() {
        return 0;
    }
    let roll = config.roll(rng.next_f64());
    let mut cumulative = 0.0;
    for (index, probability) in probabilities.iter().enumerate() {
        cumulative += *probability;
        if roll <= cumulative {
            return index;
        }
    }
    probabilities.len() - 1
}

fn legal_with_fallback(
    observation: &Observation,
    desired: DecisionAction,
) -> Option<DecisionAction> {
    match desired {
        DecisionAction::Fold if observation.legal.can_fold => Some(desired),
        DecisionAction::Check if observation.legal.can_check => Some(desired),
        DecisionAction::Call if observation.legal.can_call => Some(desired),
        DecisionAction::Bet { .. } | DecisionAction::RaiseTo { .. } | DecisionAction::AllIn => {
            if observation.validate_action(desired).is_ok() {
                Some(desired)
            } else if observation.legal.can_call {
                Some(DecisionAction::Call)
            } else if observation.legal.can_check {
                Some(DecisionAction::Check)
            } else if observation.legal.can_fold {
                Some(DecisionAction::Fold)
            } else {
                None
            }
        }
        _ => {
            if observation.legal.can_check {
                Some(DecisionAction::Check)
            } else if observation.legal.can_call {
                Some(DecisionAction::Call)
            } else if observation.legal.can_fold {
                Some(DecisionAction::Fold)
            } else {
                None
            }
        }
    }
}

fn blueprint_action(
    observation: &Observation,
    state: &PreflopState,
    class: HandClass,
    blueprint: &PreflopBlueprint,
    config: &Config,
    rng: &mut Rng,
) -> Option<DecisionAction> {
    if state.layout.dealt_count != 2 {
        return None;
    }
    let stack_bb = state.effective_stack_bb;
    if !(25.0..=180.0).contains(&stack_bb) {
        return None;
    }
    let index = class_index(class);
    let own_id = observation.player_id.as_str();
    let is_button = state.position.seat == state.layout.button_seat;
    let is_bb = state.position.seat == state.layout.bb_seat;
    let bb = state.bb;
    let current_bet_bb = state.current_bet as f64 / bb as f64;

    let (node, action_index_to_action): (&str, Vec<DecisionAction>) = if is_button
        && state.raise_count == 0
        && state.limpers == 0
        && observation.legal.to_call > 0
    {
        (
            NODE_SB_OPEN,
            vec![
                DecisionAction::Fold,
                DecisionAction::Call,
                make_raise(observation, round_chips(bb as f64 * 2.5))
                    .unwrap_or(DecisionAction::Call),
            ],
        )
    } else if is_bb && state.raise_count == 0 && state.limpers > 0 && state.to_call == 0 {
        (
            NODE_BB_VS_LIMP,
            vec![
                DecisionAction::Check,
                make_raise(observation, round_chips(bb as f64 * 3.5))
                    .unwrap_or(DecisionAction::Check),
            ],
        )
    } else if is_bb
        && state.raise_count == 1
        && state.last_raiser.as_deref() != Some(own_id)
        && (1.7..=3.6).contains(&current_bet_bb)
    {
        (
            NODE_BB_VS_RAISE,
            vec![
                DecisionAction::Fold,
                DecisionAction::Call,
                make_raise(observation, round_chips(state.current_bet as f64 * 3.2))
                    .unwrap_or(DecisionAction::Call),
            ],
        )
    } else if is_button
        && state.raise_count == 1
        && state.last_raiser.as_deref() != Some(own_id)
        && state.last_raiser.as_deref()
            == Some(
                observation
                    .players
                    .iter()
                    .find(|p| p.seat == state.layout.bb_seat)
                    .map(|p| p.id.as_str())
                    .unwrap_or(""),
            )
        && (2.8..=4.5).contains(&current_bet_bb)
    {
        (
            NODE_SB_VS_LIMP_RAISE,
            vec![
                DecisionAction::Fold,
                DecisionAction::Call,
                make_raise(observation, round_chips(state.current_bet as f64 * 2.6))
                    .unwrap_or(DecisionAction::Call),
            ],
        )
    } else if is_button
        && state.raise_count == 2
        && state.last_raiser.as_deref() != Some(own_id)
        && (5.0..=12.5).contains(&current_bet_bb)
    {
        (
            NODE_SB_VS_3BET,
            vec![
                DecisionAction::Fold,
                DecisionAction::Call,
                make_raise(observation, round_chips(state.current_bet as f64 * 2.5))
                    .unwrap_or(DecisionAction::Call),
            ],
        )
    } else if is_bb && state.raise_count >= 3 && current_bet_bb >= 12.0 {
        (
            NODE_BB_VS_4BET,
            vec![DecisionAction::Fold, DecisionAction::Call],
        )
    } else if is_bb
        && state.raise_count == 2
        && state.last_raiser.as_deref() != Some(own_id)
        && (6.0..=12.5).contains(&current_bet_bb)
    {
        (
            NODE_BB_VS_LIMP_3BET,
            vec![DecisionAction::Fold, DecisionAction::Call],
        )
    } else {
        return None;
    };

    let probabilities: Vec<f64> = blueprint
        .probabilities(node, index)
        .map(|slice| slice.to_vec())
        .unwrap_or_default();
    if probabilities.is_empty() || probabilities.len() < action_index_to_action.len() {
        return None;
    }
    let chosen = choose_probability(&probabilities[..action_index_to_action.len()], rng, config);
    let desired = action_index_to_action[chosen];
    legal_with_fallback(observation, desired)
}
