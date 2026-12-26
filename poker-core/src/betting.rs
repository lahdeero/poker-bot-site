use crate::chips::Chips;
use crate::player::PlayerId;
use crate::state::HandState;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Fold,
    Check,
    Call,
    Bet { total: Chips },
    RaiseTo { total: Chips },
    AllIn,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalActions {
    pub to_call: Chips,
    pub can_fold: bool,
    pub can_check: bool,
    pub can_call: bool,
    pub min_raise_to: Option<Chips>,
    pub max_raise_to: Option<Chips>,
}

pub fn current_bet(h: &HandState) -> u64 {
    h.seats.values().map(|s| s.street).max().unwrap_or(0)
}

pub fn legal_for(h: &HandState, stack: u64, id: PlayerId) -> LegalActions {
    let seat = &h.seats[&id];
    let current = current_bet(h);
    let call = current.saturating_sub(seat.street);
    let total_max = seat.street.saturating_add(stack);
    let opponents = h
        .seats
        .iter()
        .any(|(other, s)| *other != id && !s.folded && !s.all_in);
    let may_raise = opponents && !h.acted.contains(&id) && total_max > current;
    let min = if current == 0 {
        h.last_full_raise
    } else {
        current.saturating_add(h.last_full_raise)
    };
    LegalActions {
        to_call: Chips(call),
        can_fold: true,
        can_check: call == 0,
        can_call: call > 0,
        min_raise_to: if may_raise && total_max >= min {
            Some(Chips(min))
        } else if may_raise {
            Some(Chips(total_max))
        } else {
            None
        },
        max_raise_to: if may_raise {
            Some(Chips(total_max))
        } else {
            None
        },
    }
}
