use crate::chips::Chips;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HoldemRules {
    pub small_blind: Chips,
    pub big_blind: Chips,
}
