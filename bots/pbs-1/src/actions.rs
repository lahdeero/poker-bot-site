//! Conversion from desired street-total wagers to legal Protocol v1 actions.

use crate::protocol::{DecisionAction, Observation};

pub fn round_chips(value: f64) -> u64 {
    if !value.is_finite() || value <= 0.0 {
        0
    } else {
        (value + 0.5).floor() as u64
    }
}

pub fn round_to_blind(value: f64, unit: u64) -> u64 {
    let unit = unit.max(1) as f64;
    let rounded = (value / unit).round() * unit;
    if rounded.is_finite() && rounded > 0.0 {
        rounded as u64
    } else {
        unit as u64
    }
}

/// True when `total` is the acting player's entire remaining stack.
pub fn is_all_in_total(observation: &Observation, total: u64) -> bool {
    let own = observation.own();
    total == own.street_contribution.saturating_add(own.stack)
}

/// Clamp a desired resulting street contribution into legal bounds and emit
/// the right bet / raise_to / all_in shape.
pub fn make_raise(observation: &Observation, target_total: u64) -> Option<DecisionAction> {
    let legal = &observation.legal;
    let min = legal.min_raise_to?;
    let max = legal.max_raise_to?;
    if max < min {
        return None;
    }
    let current_bet = observation.current_bet();
    let total = target_total.clamp(min, max);
    if total <= current_bet {
        return None;
    }
    if total == max && is_all_in_total(observation, total) {
        return Some(DecisionAction::AllIn);
    }
    if current_bet == 0 {
        Some(DecisionAction::Bet { total })
    } else {
        Some(DecisionAction::RaiseTo { total })
    }
}

/// Emit `all_in` only if legal and meaningful; otherwise return None.
pub fn make_all_in(observation: &Observation) -> Option<DecisionAction> {
    let legal = &observation.legal;
    if !legal.can_raise() {
        return None;
    }
    let own = observation.own();
    let max = own.street_contribution.saturating_add(own.stack);
    if max <= observation.current_bet() {
        return None;
    }
    Some(DecisionAction::AllIn)
}

pub fn prefer_fold(observation: &Observation) -> Result<DecisionAction, String> {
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

pub fn prefer_check_or_call(observation: &Observation) -> Result<DecisionAction, String> {
    if observation.legal.can_check {
        Ok(DecisionAction::Check)
    } else if observation.legal.can_call {
        Ok(DecisionAction::Call)
    } else if observation.legal.can_fold {
        Ok(DecisionAction::Fold)
    } else {
        Err("no legal action available".into())
    }
}
