use std::collections::{HashMap, HashSet};

use crate::betting::{legal_for, LegalActions};
use crate::cards::Card;
use crate::chips::Chips;
use crate::config::HoldemRules;
use crate::error::GameError;
use crate::evaluator::HandRank;
use crate::player::{HandId, Player, PlayerId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Street {
    Preflop,
    Flop,
    Turn,
    River,
    Showdown,
    Complete,
}

#[derive(Clone, Debug)]
pub(crate) struct SeatHand {
    pub(crate) street: u64,
    pub(crate) total: u64,
    pub(crate) folded: bool,
    pub(crate) all_in: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct HandState {
    pub(crate) id: HandId,
    pub(crate) button: PlayerId,
    pub(crate) street: Street,
    pub(crate) board: Vec<Card>,
    pub(crate) holes: HashMap<PlayerId, [Card; 2]>,
    pub(crate) deck: Vec<Card>,
    pub(crate) cursor: usize,
    pub(crate) seats: HashMap<PlayerId, SeatHand>,
    pub(crate) actor: Option<PlayerId>,
    pub(crate) pending: HashSet<PlayerId>,
    pub(crate) acted: HashSet<PlayerId>,
    pub(crate) last_full_raise: u64,
}

#[derive(Clone, Debug)]
pub struct PlayerView {
    pub id: PlayerId,
    pub seat: u16,
    pub stack: Chips,
    pub street_contribution: Chips,
    pub total_contribution: Chips,
    pub folded: bool,
    pub all_in: bool,
    pub hole_cards: Option<[Card; 2]>,
}

#[derive(Clone, Debug)]
pub struct PublicView {
    pub hand_id: HandId,
    pub street: Street,
    pub board: Vec<Card>,
    pub actor: Option<PlayerId>,
    pub pot: Chips,
    pub players: Vec<PlayerView>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PotAward {
    pub amount: Chips,
    pub winners: Vec<PlayerId>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HandResult {
    pub hand_id: HandId,
    pub awards: Vec<PotAward>,
    pub ranks: HashMap<PlayerId, HandRank>,
}

/// Authoritative table state. Hole cards remain private to this object.
#[derive(Clone, Debug)]
pub struct Game {
    pub(crate) rules: HoldemRules,
    pub(crate) players: Vec<Player>,
    pub(crate) button: Option<u16>,
    pub(crate) next_hand: u64,
    pub(crate) hand: Option<HandState>,
    pub(crate) last_result: Option<HandResult>,
}

impl Game {
    pub fn new(rules: HoldemRules) -> Result<Self, GameError> {
        if rules.small_blind.0 == 0 || rules.big_blind.0 < rules.small_blind.0 {
            return Err(GameError::InvalidConfig);
        }
        Ok(Self {
            rules,
            players: Vec::new(),
            button: None,
            next_hand: 1,
            hand: None,
            last_result: None,
        })
    }

    pub fn players(&self) -> &[Player] {
        &self.players
    }

    pub fn add_player(&mut self, player: Player) -> Result<(), GameError> {
        if self.hand.is_some() {
            return Err(GameError::HandAlreadyRunning);
        }
        if self.players.iter().any(|p| p.id == player.id) {
            return Err(GameError::DuplicatePlayer);
        }
        if self.players.iter().any(|p| p.seat == player.seat) {
            return Err(GameError::DuplicateSeat);
        }
        self.players
            .iter()
            .try_fold(player.stack.0, |total, p| total.checked_add(p.stack.0))
            .ok_or(GameError::AmountOverflow)?;
        self.players.push(player);
        self.players.sort_by_key(|p| p.seat);
        Ok(())
    }

    pub fn remove_player(&mut self, id: PlayerId) -> Result<Player, GameError> {
        if self.hand.is_some() {
            return Err(GameError::HandAlreadyRunning);
        }
        let index = self
            .players
            .iter()
            .position(|p| p.id == id)
            .ok_or(GameError::PlayerNotFound)?;
        Ok(self.players.remove(index))
    }

    pub(crate) fn order(&self) -> Vec<PlayerId> {
        self.players.iter().map(|p| p.id).collect()
    }

    pub(crate) fn next_in(order: &[PlayerId], after: PlayerId) -> PlayerId {
        let i = order.iter().position(|p| *p == after).unwrap();
        order[(i + 1) % order.len()]
    }

    pub(crate) fn next_with_stack(&self, order: &[PlayerId], after: PlayerId) -> PlayerId {
        let mut id = after;
        loop {
            id = Self::next_in(order, id);
            if self.players.iter().any(|p| p.id == id && p.stack.0 > 0) {
                return id;
            }
        }
    }

    pub(crate) fn player(&self, id: PlayerId) -> Result<&Player, GameError> {
        self.players
            .iter()
            .find(|p| p.id == id)
            .ok_or(GameError::PlayerNotFound)
    }

    pub(crate) fn player_mut(&mut self, id: PlayerId) -> Result<&mut Player, GameError> {
        self.players
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or(GameError::PlayerNotFound)
    }

    pub(crate) fn hand(&self) -> Result<&HandState, GameError> {
        self.hand.as_ref().ok_or(GameError::HandNotRunning)
    }

    pub(crate) fn hand_mut(&mut self) -> Result<&mut HandState, GameError> {
        self.hand.as_mut().ok_or(GameError::HandNotRunning)
    }

    pub fn legal_actions_for_current_player(&self) -> Result<LegalActions, GameError> {
        let h = self.hand()?;
        let id = h.actor.ok_or(GameError::IllegalAction)?;
        Ok(legal_for(h, self.player(id)?.stack.0, id))
    }

    pub fn current_actor(&self) -> Result<Option<PlayerId>, GameError> {
        Ok(self.hand()?.actor)
    }

    pub fn public_view(&self, viewer: Option<PlayerId>) -> Result<PublicView, GameError> {
        let h = self.hand()?;
        let mut players = Vec::new();
        for p in &self.players {
            if let Some(s) = h.seats.get(&p.id) {
                players.push(PlayerView {
                    id: p.id,
                    seat: p.seat,
                    stack: p.stack,
                    street_contribution: Chips(s.street),
                    total_contribution: Chips(s.total),
                    folded: s.folded,
                    all_in: s.all_in,
                    hole_cards: if viewer == Some(p.id) {
                        h.holes.get(&p.id).copied()
                    } else {
                        None
                    },
                });
            }
        }
        let pot = h.seats.values().map(|s| s.total).sum();
        Ok(PublicView {
            hand_id: h.id,
            street: h.street,
            board: h.board.clone(),
            actor: h.actor,
            pot: Chips(pot),
            players,
        })
    }

    pub fn last_result(&self) -> Option<&HandResult> {
        self.last_result.as_ref()
    }

    pub fn hole_cards_for(&self, player: PlayerId) -> Result<Option<[Card; 2]>, GameError> {
        Ok(self.hand()?.holes.get(&player).copied())
    }
}
