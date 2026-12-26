//! Deterministic, transport-agnostic Texas Hold'em rules and hand evaluation.
//!
//! The caller supplies a shuffled deck to [`Game::start_hand`]. No randomness,
//! persistence, serialization, or hidden-card disclosure policy is implicit.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[repr(u8)]
pub enum Suit {
    Clubs = 0,
    Diamonds = 1,
    Hearts = 2,
    Spades = 3,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[repr(u8)]
pub enum Rank {
    Two = 2,
    Three,
    Four,
    Five,
    Six,
    Seven,
    Eight,
    Nine,
    Ten,
    Jack,
    Queen,
    King,
    Ace,
}

impl Rank {
    fn value(self) -> u8 {
        self as u8
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct Card {
    pub rank: Rank,
    pub suit: Suit,
}

impl Card {
    pub const fn new(rank: Rank, suit: Suit) -> Self {
        Self { rank, suit }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvalError {
    WrongCardCount,
    DuplicateCard,
    IncompleteBoard,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Category {
    HighCard,
    OnePair,
    TwoPair,
    ThreeOfAKind,
    Straight,
    Flush,
    FullHouse,
    FourOfAKind,
    StraightFlush,
}

/// Category-specific tie breakers are ordered from most to least significant.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct HandRank {
    pub category: Category,
    pub kickers: [u8; 5],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BestHand {
    pub rank: HandRank,
    pub cards: [Card; 5],
}

/// Rules boundary for selecting a player's showdown hand. The current engine
/// implements only Texas Hold'em; another variant can supply a different
/// selection policy without changing the five-card evaluator.
pub trait PokerVariant {
    fn evaluate(hole: [Card; 2], board: &[Card]) -> Result<BestHand, EvalError>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TexasHoldem;

impl PokerVariant for TexasHoldem {
    fn evaluate(hole: [Card; 2], board: &[Card]) -> Result<BestHand, EvalError> {
        best_holdem_hand(hole, board)
    }
}

fn validate_unique(cards: &[Card]) -> Result<(), EvalError> {
    let mut seen = HashSet::new();
    if cards.iter().any(|c| !seen.insert(*c)) {
        Err(EvalError::DuplicateCard)
    } else {
        Ok(())
    }
}

fn straight_high(mut ranks: Vec<u8>) -> Option<u8> {
    ranks.sort_unstable();
    ranks.dedup();
    if ranks.contains(&14) {
        ranks.insert(0, 1);
    }
    ranks
        .windows(5)
        .filter(|w| w[4] - w[0] == 4)
        .map(|w| w[4])
        .max()
}

pub fn evaluate_five(cards: [Card; 5]) -> Result<HandRank, EvalError> {
    validate_unique(&cards)?;
    let flush = cards.iter().all(|c| c.suit == cards[0].suit);
    let mut counts = BTreeMap::<u8, u8>::new();
    for c in cards {
        *counts.entry(c.rank.value()).or_default() += 1;
    }
    let mut groups: Vec<(u8, u8)> = counts.iter().map(|(&r, &n)| (n, r)).collect();
    groups.sort_by(|a, b| b.cmp(a));
    let all: Vec<u8> = cards.iter().map(|c| c.rank.value()).collect();
    let straight = straight_high(all.clone());
    let mut k = [0; 5];
    let category = if flush && straight.is_some() {
        k[0] = straight.unwrap();
        Category::StraightFlush
    } else if groups[0].0 == 4 {
        k[0] = groups[0].1;
        k[1] = groups[1].1;
        Category::FourOfAKind
    } else if groups[0].0 == 3 && groups[1].0 == 2 {
        k[0] = groups[0].1;
        k[1] = groups[1].1;
        Category::FullHouse
    } else if flush {
        let mut r = all;
        r.sort_unstable_by(|a, b| b.cmp(a));
        k.copy_from_slice(&r);
        Category::Flush
    } else if let Some(high) = straight {
        k[0] = high;
        Category::Straight
    } else if groups[0].0 == 3 {
        k[0] = groups[0].1;
        let mut rest: Vec<_> = groups.iter().skip(1).map(|g| g.1).collect();
        rest.sort_unstable_by(|a, b| b.cmp(a));
        k[1..3].copy_from_slice(&rest);
        Category::ThreeOfAKind
    } else if groups[0].0 == 2 && groups[1].0 == 2 {
        k[0] = groups[0].1.max(groups[1].1);
        k[1] = groups[0].1.min(groups[1].1);
        k[2] = groups[2].1;
        Category::TwoPair
    } else if groups[0].0 == 2 {
        k[0] = groups[0].1;
        let mut rest: Vec<_> = groups.iter().skip(1).map(|g| g.1).collect();
        rest.sort_unstable_by(|a, b| b.cmp(a));
        k[1..4].copy_from_slice(&rest);
        Category::OnePair
    } else {
        let mut r = all;
        r.sort_unstable_by(|a, b| b.cmp(a));
        k.copy_from_slice(&r);
        Category::HighCard
    };
    Ok(HandRank {
        category,
        kickers: k,
    })
}

pub fn best_holdem_hand(hole: [Card; 2], board: &[Card]) -> Result<BestHand, EvalError> {
    if board.len() != 5 {
        return Err(EvalError::IncompleteBoard);
    }
    let all = [
        hole[0], hole[1], board[0], board[1], board[2], board[3], board[4],
    ];
    validate_unique(&all)?;
    let mut best: Option<BestHand> = None;
    for a in 0..3 {
        for b in a + 1..4 {
            for c in b + 1..5 {
                for d in c + 1..6 {
                    for e in d + 1..7 {
                        let cards = [all[a], all[b], all[c], all[d], all[e]];
                        let rank = evaluate_five(cards)?;
                        if best.as_ref().is_none_or(|old| rank > old.rank) {
                            best = Some(BestHand { rank, cards });
                        }
                    }
                }
            }
        }
    }
    Ok(best.expect("seven cards contain five-card subsets"))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd)]
pub struct Chips(pub u64);
impl Chips {
    pub fn checked_add(self, rhs: Self) -> Option<Self> {
        self.0.checked_add(rhs.0).map(Self)
    }
    pub fn checked_sub(self, rhs: Self) -> Option<Self> {
        self.0.checked_sub(rhs.0).map(Self)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct PlayerId(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct HandId(pub u64);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Player {
    pub id: PlayerId,
    pub seat: u16,
    pub stack: Chips,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HoldemRules {
    pub small_blind: Chips,
    pub big_blind: Chips,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GameError {
    InvalidConfig,
    DuplicatePlayer,
    DuplicateSeat,
    PlayerNotFound,
    HandAlreadyRunning,
    NotEnoughPlayers,
    InvalidDeck,
    HandNotRunning,
    WrongActor,
    IllegalAction,
    AmountOverflow,
    InvalidBoard,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Street {
    Preflop,
    Flop,
    Turn,
    River,
    Showdown,
    Complete,
}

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

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    HandStarted {
        hand_id: HandId,
        button: PlayerId,
    },
    BlindPosted {
        player: PlayerId,
        amount: Chips,
        big: bool,
    },
    CardsDealt {
        player: PlayerId,
    },
    ActionTaken {
        player: PlayerId,
        action: Action,
        paid: Chips,
    },
    StreetAdvanced {
        street: Street,
    },
    BoardDealt {
        cards: Vec<Card>,
    },
    PlayerFolded {
        player: PlayerId,
    },
    PlayerAllIn {
        player: PlayerId,
    },
    PotAwarded {
        amount: Chips,
        winners: Vec<PlayerId>,
    },
    HandCompleted {
        hand_id: HandId,
    },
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

#[derive(Clone, Debug)]
struct SeatHand {
    street: u64,
    total: u64,
    folded: bool,
    all_in: bool,
}

#[derive(Clone, Debug)]
struct HandState {
    id: HandId,
    button: PlayerId,
    street: Street,
    board: Vec<Card>,
    holes: HashMap<PlayerId, [Card; 2]>,
    deck: Vec<Card>,
    cursor: usize,
    seats: HashMap<PlayerId, SeatHand>,
    actor: Option<PlayerId>,
    pending: HashSet<PlayerId>,
    acted: HashSet<PlayerId>,
    last_full_raise: u64,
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

/// Authoritative table state. Hole cards remain private to this object.
#[derive(Clone, Debug)]
pub struct Game {
    rules: HoldemRules,
    players: Vec<Player>,
    button: Option<u16>,
    next_hand: u64,
    hand: Option<HandState>,
    last_result: Option<HandResult>,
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
    fn order(&self) -> Vec<PlayerId> {
        self.players.iter().map(|p| p.id).collect()
    }
    fn next_in(order: &[PlayerId], after: PlayerId) -> PlayerId {
        let i = order.iter().position(|p| *p == after).unwrap();
        order[(i + 1) % order.len()]
    }
    fn next_with_stack(&self, order: &[PlayerId], after: PlayerId) -> PlayerId {
        let mut id = after;
        loop {
            id = Self::next_in(order, id);
            if self.players.iter().any(|p| p.id == id && p.stack.0 > 0) {
                return id;
            }
        }
    }
    fn player(&self, id: PlayerId) -> Result<&Player, GameError> {
        self.players
            .iter()
            .find(|p| p.id == id)
            .ok_or(GameError::PlayerNotFound)
    }
    fn player_mut(&mut self, id: PlayerId) -> Result<&mut Player, GameError> {
        self.players
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or(GameError::PlayerNotFound)
    }
    fn hand(&self) -> Result<&HandState, GameError> {
        self.hand.as_ref().ok_or(GameError::HandNotRunning)
    }
    fn hand_mut(&mut self) -> Result<&mut HandState, GameError> {
        self.hand.as_mut().ok_or(GameError::HandNotRunning)
    }

    /// Begin a hand using a complete, unique, caller-shuffled 52-card deck.
    pub fn start_hand(&mut self, deck: Vec<Card>) -> Result<Vec<Event>, GameError> {
        if self.hand.is_some() {
            return Err(GameError::HandAlreadyRunning);
        }
        if self.players.iter().filter(|p| p.stack.0 > 0).count() < 2 {
            return Err(GameError::NotEnoughPlayers);
        }
        if deck.len() != 52 || validate_unique(&deck).is_err() {
            return Err(GameError::InvalidDeck);
        }
        let order = self.order();
        let button = match self.button {
            None => self.next_with_stack(&order, *order.last().unwrap()),
            Some(seat) => {
                let prior = self
                    .players
                    .iter()
                    .find(|p| p.seat == seat)
                    .map(|p| p.id)
                    .unwrap_or(*order.last().unwrap());
                self.next_with_stack(&order, prior)
            }
        };
        self.button = Some(self.player(button)?.seat);
        let heads_up = self.players.iter().filter(|p| p.stack.0 > 0).count() == 2;
        let sb = if heads_up {
            button
        } else {
            self.next_with_stack(&order, button)
        };
        let bb = self.next_with_stack(&order, sb);
        let id = HandId(self.next_hand);
        self.next_hand += 1;
        let mut seats = HashMap::new();
        for p in &self.players {
            seats.insert(
                p.id,
                SeatHand {
                    street: 0,
                    total: 0,
                    folded: p.stack.0 == 0,
                    all_in: p.stack.0 == 0,
                },
            );
        }
        let mut events = vec![Event::HandStarted {
            hand_id: id,
            button,
        }];
        for (pid, big) in [(sb, false), (bb, true)] {
            let blind = if big {
                self.rules.big_blind.0
            } else {
                self.rules.small_blind.0
            };
            let amount = blind.min(self.player(pid)?.stack.0);
            self.player_mut(pid)?.stack.0 -= amount;
            let sh = seats.get_mut(&pid).unwrap();
            sh.street += amount;
            sh.total += amount;
            sh.all_in = self.player(pid)?.stack.0 == 0;
            events.push(Event::BlindPosted {
                player: pid,
                amount: Chips(amount),
                big,
            });
        }
        let mut holes = HashMap::new();
        // Deal clockwise one card at a time, beginning left of the button.
        let first = if heads_up {
            button
        } else {
            Self::next_in(&order, button)
        };
        let recipients: Vec<_> = (0..order.len())
            .map(|n| {
                let mut p = first;
                for _ in 0..n {
                    p = Self::next_in(&order, p);
                }
                p
            })
            .filter(|p| !seats[p].folded)
            .collect();
        // Keep the deterministic deck convention compatible with normal dealing:
        // one card around the table, then the second card around the table.
        for (index, pid) in recipients.iter().enumerate() {
            holes.insert(*pid, [deck[index], deck[recipients.len() + index]]);
            events.push(Event::CardsDealt { player: *pid });
        }
        let cursor = recipients.len() * 2;
        let actor = if heads_up {
            button
        } else {
            self.next_with_stack(&order, bb)
        };
        let pending: HashSet<_> = recipients
            .iter()
            .copied()
            .filter(|p| !seats[p].all_in && !seats[p].folded)
            .collect();
        let mut next_actor = actor;
        if !pending.contains(&next_actor) {
            for _ in 0..order.len() {
                next_actor = Self::next_in(&order, next_actor);
                if pending.contains(&next_actor) {
                    break;
                }
            }
        }
        self.hand = Some(HandState {
            id,
            button,
            street: Street::Preflop,
            board: Vec::new(),
            holes,
            deck,
            cursor,
            seats,
            actor: Some(next_actor),
            pending,
            acted: HashSet::new(),
            last_full_raise: self.rules.big_blind.0,
        });
        self.last_result = None;
        Ok(events)
    }

    fn current_bet(h: &HandState) -> u64 {
        h.seats.values().map(|s| s.street).max().unwrap_or(0)
    }
    fn to_call(h: &HandState, id: PlayerId) -> u64 {
        Self::current_bet(h).saturating_sub(h.seats[&id].street)
    }
    fn can_raise(h: &HandState, id: PlayerId) -> bool {
        !h.acted.contains(&id)
    }
    fn legal_for(h: &HandState, p: &Player, id: PlayerId) -> LegalActions {
        let call = Self::to_call(h, id);
        let current = Self::current_bet(h);
        let total_max = h.seats[&id].street.saturating_add(p.stack.0);
        let opponents = h
            .seats
            .iter()
            .any(|(other, s)| *other != id && !s.folded && !s.all_in);
        let may_raise = opponents && Self::can_raise(h, id) && total_max > current;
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
    pub fn legal_actions_for_current_player(&self) -> Result<LegalActions, GameError> {
        let h = self.hand()?;
        let id = h.actor.ok_or(GameError::IllegalAction)?;
        Ok(Self::legal_for(h, self.player(id)?, id))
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

    /// Apply exactly one action. Rejected actions leave the complete game unchanged.
    pub fn apply_action(
        &mut self,
        actor: PlayerId,
        action: Action,
    ) -> Result<Vec<Event>, GameError> {
        let snapshot = self.clone();
        match self.apply_action_inner(actor, action) {
            Ok(e) => Ok(e),
            Err(err) => {
                *self = snapshot;
                Err(err)
            }
        }
    }
    fn apply_action_inner(
        &mut self,
        actor: PlayerId,
        action: Action,
    ) -> Result<Vec<Event>, GameError> {
        let h = self.hand()?;
        if h.actor != Some(actor) {
            return Err(GameError::WrongActor);
        }
        let legal = Self::legal_for(h, self.player(actor)?, actor);
        let prior_bet = Self::current_bet(h);
        let prior_actor_street = h.seats[&actor].street;
        let stack = self.player(actor)?.stack.0;
        let max = prior_actor_street
            .checked_add(stack)
            .ok_or(GameError::AmountOverflow)?;
        let (target, fold, raise) = match action {
            Action::Fold => (prior_actor_street, true, false),
            Action::Check if legal.can_check => (prior_actor_street, false, false),
            Action::Call if legal.can_call => (
                prior_actor_street.saturating_add(legal.to_call.0.min(stack)),
                false,
                false,
            ),
            Action::Bet { total }
                if prior_bet == 0
                    && total.0 <= max
                    && total.0 >= self.rules.big_blind.0
                    && legal.max_raise_to.is_some() =>
            {
                (total.0, false, true)
            }
            Action::RaiseTo { total }
                if prior_bet > 0
                    && total.0 <= max
                    && total.0 > prior_bet
                    && legal.max_raise_to.is_some()
                    && (total.0 >= prior_bet.saturating_add(self.hand()?.last_full_raise)
                        || total.0 == max) =>
            {
                (total.0, false, true)
            }
            Action::AllIn if max > prior_actor_street => (max, false, max > prior_bet),
            _ => return Err(GameError::IllegalAction),
        };
        if raise && legal.max_raise_to.is_none() {
            return Err(GameError::IllegalAction);
        }
        let paid = target.saturating_sub(prior_actor_street);
        if paid > stack {
            return Err(GameError::IllegalAction);
        }
        self.player_mut(actor)?.stack.0 -= paid;
        let is_all_in = self.player(actor)?.stack.0 == 0;
        {
            let h = self.hand_mut()?;
            let s = h.seats.get_mut(&actor).unwrap();
            s.street = target;
            s.total = s.total.checked_add(paid).ok_or(GameError::AmountOverflow)?;
            s.all_in = is_all_in;
            if fold {
                s.folded = true;
            }
            h.pending.remove(&actor);
            h.acted.insert(actor);
            let new_bet = Self::current_bet(h);
            if new_bet > prior_bet {
                let size = new_bet - prior_bet;
                let full = size >= h.last_full_raise;
                if full {
                    h.last_full_raise = size;
                    h.acted.clear();
                    h.acted.insert(actor);
                    h.pending = h
                        .seats
                        .iter()
                        .filter_map(|(id, s)| {
                            (*id != actor && !s.folded && !s.all_in).then_some(*id)
                        })
                        .collect();
                } else {
                    for (id, s) in &h.seats {
                        if *id != actor && !s.folded && !s.all_in && s.street < new_bet {
                            h.pending.insert(*id);
                        }
                    }
                }
            }
        }
        let mut events = vec![Event::ActionTaken {
            player: actor,
            action,
            paid: Chips(paid),
        }];
        if fold {
            events.push(Event::PlayerFolded { player: actor });
        }
        if is_all_in && !fold {
            events.push(Event::PlayerAllIn { player: actor });
        }
        self.progress(&mut events)?;
        Ok(events)
    }
    fn refresh_actor(&mut self) {
        let Some(h) = self.hand.as_mut() else {
            return;
        };
        if h.pending.is_empty() {
            h.actor = None;
            return;
        }
        let order: Vec<_> = self.players.iter().map(|p| p.id).collect();
        let from = h.actor.unwrap_or(h.button);
        let mut next = from;
        for _ in 0..order.len() {
            next = Self::next_in(&order, next);
            if h.pending.contains(&next) {
                h.actor = Some(next);
                return;
            }
        }
        h.actor = Some(*h.pending.iter().next().unwrap());
    }
    fn progress(&mut self, events: &mut Vec<Event>) -> Result<(), GameError> {
        loop {
            let (alive, amount, id) = {
                let h = self.hand()?;
                (
                    h.seats
                        .iter()
                        .filter(|(_, s)| !s.folded)
                        .map(|(id, _)| *id)
                        .collect::<Vec<_>>(),
                    h.seats.values().map(|s| s.total).sum::<u64>(),
                    h.id,
                )
            };
            if alive.len() == 1 {
                let winner = alive[0];
                let new_stack = self
                    .player(winner)?
                    .stack
                    .0
                    .checked_add(amount)
                    .ok_or(GameError::AmountOverflow)?;
                self.player_mut(winner)?.stack.0 = new_stack;
                events.push(Event::PotAwarded {
                    amount: Chips(amount),
                    winners: vec![winner],
                });
                events.push(Event::HandCompleted { hand_id: id });
                self.last_result = Some(HandResult {
                    hand_id: id,
                    awards: vec![PotAward {
                        amount: Chips(amount),
                        winners: vec![winner],
                    }],
                    ranks: HashMap::new(),
                });
                self.hand = None;
                return Ok(());
            }
            let (able, pending) = {
                let h = self.hand()?;
                (
                    h.seats
                        .iter()
                        .filter(|(_, s)| !s.folded && !s.all_in)
                        .count(),
                    !h.pending.is_empty(),
                )
            };
            if pending {
                self.refresh_actor();
                return Ok(());
            }
            if able <= 1 {
                self.runout(events)?;
                return Ok(());
            }
            let street = self.hand()?.street;
            if street == Street::River {
                self.settle(events)?;
                return Ok(());
            }
            let (new_street, count) = match street {
                Street::Preflop => (Street::Flop, 3),
                Street::Flop => (Street::Turn, 1),
                Street::Turn => (Street::River, 1),
                _ => return Err(GameError::IllegalAction),
            };
            self.deal_board(count)?;
            let big_blind = self.rules.big_blind.0;
            {
                let h = self.hand_mut()?;
                h.street = new_street;
                h.pending = h
                    .seats
                    .iter()
                    .filter_map(|(id, s)| (!s.folded && !s.all_in).then_some(*id))
                    .collect();
                h.acted.clear();
                h.last_full_raise = big_blind;
            }
            events.push(Event::StreetAdvanced { street: new_street });
            let cards = self.hand()?.board.clone();
            events.push(Event::BoardDealt { cards });
            if self.hand()?.pending.is_empty() {
                continue;
            }
            self.refresh_actor();
            return Ok(());
        }
    }
    fn deal_board(&mut self, count: usize) -> Result<(), GameError> {
        let h = self.hand_mut()?;
        if h.cursor + count > h.deck.len() {
            return Err(GameError::InvalidDeck);
        }
        h.board
            .extend_from_slice(&h.deck[h.cursor..h.cursor + count]);
        h.cursor += count;
        Ok(())
    }
    fn runout(&mut self, events: &mut Vec<Event>) -> Result<(), GameError> {
        while self.hand()?.board.len() < 5 {
            let (st, count) = match self.hand()?.board.len() {
                0 => (Street::Flop, 3),
                3 => (Street::Turn, 1),
                4 => (Street::River, 1),
                _ => (Street::Showdown, 0),
            };
            if count > 0 {
                self.deal_board(count)?;
                self.hand_mut()?.street = st;
                events.push(Event::StreetAdvanced { street: st });
                events.push(Event::BoardDealt {
                    cards: self.hand()?.board.clone(),
                });
            }
        }
        self.hand_mut()?.street = Street::Showdown;
        self.settle(events)
    }
    fn settle(&mut self, events: &mut Vec<Event>) -> Result<(), GameError> {
        let h = self.hand()?.clone();
        let levels: BTreeSet<u64> = h
            .seats
            .values()
            .map(|s| s.total)
            .filter(|x| *x > 0)
            .collect();
        let mut previous = 0;
        let mut awards = Vec::new();
        let mut ranks = HashMap::new();
        for level in levels.iter().copied() {
            let contributors: Vec<_> = h
                .seats
                .iter()
                .filter(|(_, s)| s.total >= level)
                .map(|(id, _)| *id)
                .collect();
            let amount = (level - previous)
                .checked_mul(contributors.len() as u64)
                .ok_or(GameError::AmountOverflow)?;
            previous = level;
            if amount == 0 {
                continue;
            }
            let eligible: Vec<_> = contributors
                .iter()
                .filter(|id| !h.seats[id].folded)
                .copied()
                .collect();
            if eligible.is_empty() {
                continue;
            }
            let winners = if eligible.len() == 1 {
                eligible
            } else {
                let mut best = None;
                let mut win = Vec::new();
                for id in eligible {
                    let rank = TexasHoldem::evaluate(h.holes[&id], &h.board)
                        .map_err(|_| GameError::InvalidBoard)?
                        .rank;
                    ranks.insert(id, rank);
                    match best {
                        None => {
                            best = Some(rank);
                            win = vec![id]
                        }
                        Some(b) if rank > b => {
                            best = Some(rank);
                            win = vec![id]
                        }
                        Some(b) if rank == b => win.push(id),
                        _ => {}
                    }
                }
                win
            };
            let share = amount / (winners.len() as u64);
            let remainder = amount % (winners.len() as u64);
            for (i, id) in self.award_order(&h, &winners).iter().enumerate() {
                let chips = share + u64::from((i as u64) < remainder);
                self.player_mut(*id)?.stack.0 = self
                    .player(*id)?
                    .stack
                    .0
                    .checked_add(chips)
                    .ok_or(GameError::AmountOverflow)?;
            }
            let ordered = self.award_order(&h, &winners);
            events.push(Event::PotAwarded {
                amount: Chips(amount),
                winners: ordered.clone(),
            });
            awards.push(PotAward {
                amount: Chips(amount),
                winners: ordered,
            });
        }
        let id = h.id;
        events.push(Event::HandCompleted { hand_id: id });
        self.last_result = Some(HandResult {
            hand_id: id,
            awards,
            ranks,
        });
        self.hand = None;
        Ok(())
    }
    fn award_order(&self, h: &HandState, winners: &[PlayerId]) -> Vec<PlayerId> {
        let all: Vec<_> = self.players.iter().map(|p| p.id).collect();
        let mut result = Vec::new();
        let mut id = h.button;
        for _ in 0..all.len() {
            id = Self::next_in(&all, id);
            if winners.contains(&id) {
                result.push(id)
            }
        }
        result
    }
    pub fn last_result(&self) -> Option<&HandResult> {
        self.last_result.as_ref()
    }
    pub fn hole_cards_for(&self, player: PlayerId) -> Result<Option<[Card; 2]>, GameError> {
        Ok(self.hand()?.holes.get(&player).copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn c(r: Rank, s: Suit) -> Card {
        Card::new(r, s)
    }
    fn hand(cards: [Card; 5]) -> HandRank {
        evaluate_five(cards).unwrap()
    }
    fn full_deck() -> Vec<Card> {
        let suits = [Suit::Clubs, Suit::Diamonds, Suit::Hearts, Suit::Spades];
        let ranks = [
            Rank::Two,
            Rank::Three,
            Rank::Four,
            Rank::Five,
            Rank::Six,
            Rank::Seven,
            Rank::Eight,
            Rank::Nine,
            Rank::Ten,
            Rank::Jack,
            Rank::Queen,
            Rank::King,
            Rank::Ace,
        ];
        ranks
            .into_iter()
            .flat_map(|r| suits.into_iter().map(move |s| c(r, s)))
            .collect()
    }
    fn game_two() -> Game {
        let mut g = Game::new(HoldemRules {
            small_blind: Chips(1),
            big_blind: Chips(2),
        })
        .unwrap();
        g.add_player(Player {
            id: PlayerId(1),
            seat: 1,
            stack: Chips(100),
        })
        .unwrap();
        g.add_player(Player {
            id: PlayerId(2),
            seat: 2,
            stack: Chips(100),
        })
        .unwrap();
        g
    }
    #[test]
    fn evaluator_covers_categories_and_wheel() {
        let wheel = [
            c(Rank::Ace, Suit::Clubs),
            c(Rank::Two, Suit::Diamonds),
            c(Rank::Three, Suit::Hearts),
            c(Rank::Four, Suit::Spades),
            c(Rank::Five, Suit::Clubs),
        ];
        let straight = [
            c(Rank::Ten, Suit::Clubs),
            c(Rank::Jack, Suit::Diamonds),
            c(Rank::Queen, Suit::Hearts),
            c(Rank::King, Suit::Spades),
            c(Rank::Ace, Suit::Clubs),
        ];
        let sf = [
            c(Rank::Ten, Suit::Hearts),
            c(Rank::Jack, Suit::Hearts),
            c(Rank::Queen, Suit::Hearts),
            c(Rank::King, Suit::Hearts),
            c(Rank::Ace, Suit::Hearts),
        ];
        let quads = [
            c(Rank::King, Suit::Clubs),
            c(Rank::King, Suit::Diamonds),
            c(Rank::King, Suit::Hearts),
            c(Rank::King, Suit::Spades),
            c(Rank::Two, Suit::Clubs),
        ];
        let fh = [
            c(Rank::King, Suit::Clubs),
            c(Rank::King, Suit::Diamonds),
            c(Rank::King, Suit::Hearts),
            c(Rank::Two, Suit::Spades),
            c(Rank::Two, Suit::Hearts),
        ];
        let flush = [
            c(Rank::Ace, Suit::Clubs),
            c(Rank::Jack, Suit::Clubs),
            c(Rank::Nine, Suit::Clubs),
            c(Rank::Five, Suit::Clubs),
            c(Rank::Two, Suit::Clubs),
        ];
        let trips = [
            c(Rank::Queen, Suit::Clubs),
            c(Rank::Queen, Suit::Diamonds),
            c(Rank::Queen, Suit::Hearts),
            c(Rank::Ace, Suit::Spades),
            c(Rank::Two, Suit::Clubs),
        ];
        let two_pair = [
            c(Rank::Jack, Suit::Clubs),
            c(Rank::Jack, Suit::Diamonds),
            c(Rank::Four, Suit::Hearts),
            c(Rank::Four, Suit::Spades),
            c(Rank::Ace, Suit::Clubs),
        ];
        let pair = [
            c(Rank::Eight, Suit::Clubs),
            c(Rank::Eight, Suit::Diamonds),
            c(Rank::Ace, Suit::Hearts),
            c(Rank::King, Suit::Spades),
            c(Rank::Two, Suit::Clubs),
        ];
        let high = [
            c(Rank::Ace, Suit::Clubs),
            c(Rank::King, Suit::Diamonds),
            c(Rank::Nine, Suit::Hearts),
            c(Rank::Five, Suit::Spades),
            c(Rank::Two, Suit::Clubs),
        ];
        for (cards, category) in [
            (high, Category::HighCard),
            (pair, Category::OnePair),
            (two_pair, Category::TwoPair),
            (trips, Category::ThreeOfAKind),
            (wheel, Category::Straight),
            (flush, Category::Flush),
            (fh, Category::FullHouse),
            (quads, Category::FourOfAKind),
            (sf, Category::StraightFlush),
        ] {
            assert_eq!(hand(cards).category, category);
        }
        assert_eq!(hand(wheel).kickers[0], 5);
        assert!(hand(straight) > hand(wheel));
    }
    #[test]
    fn evaluator_compares_kickers_ignores_suit_and_rejects_duplicates() {
        let a = [
            c(Rank::Ace, Suit::Clubs),
            c(Rank::Ace, Suit::Diamonds),
            c(Rank::King, Suit::Hearts),
            c(Rank::Queen, Suit::Spades),
            c(Rank::Jack, Suit::Clubs),
        ];
        let b = [
            c(Rank::Ace, Suit::Hearts),
            c(Rank::Ace, Suit::Spades),
            c(Rank::Queen, Suit::Clubs),
            c(Rank::Jack, Suit::Diamonds),
            c(Rank::Ten, Suit::Hearts),
        ];
        assert!(hand(a) > hand(b));
        let x = [
            c(Rank::Ace, Suit::Clubs),
            c(Rank::King, Suit::Clubs),
            c(Rank::Nine, Suit::Clubs),
            c(Rank::Five, Suit::Clubs),
            c(Rank::Two, Suit::Clubs),
        ];
        let y = [
            c(Rank::Ace, Suit::Hearts),
            c(Rank::King, Suit::Hearts),
            c(Rank::Nine, Suit::Hearts),
            c(Rank::Five, Suit::Hearts),
            c(Rank::Two, Suit::Hearts),
        ];
        assert_eq!(hand(x), hand(y));
        assert_eq!(
            evaluate_five([x[0], x[0], x[2], x[3], x[4]]),
            Err(EvalError::DuplicateCard)
        );
    }
    #[test]
    fn best_seven_can_use_only_the_board() {
        let hole = [c(Rank::Two, Suit::Clubs), c(Rank::Three, Suit::Diamonds)];
        let board = [
            c(Rank::Ten, Suit::Hearts),
            c(Rank::Jack, Suit::Hearts),
            c(Rank::Queen, Suit::Hearts),
            c(Rank::King, Suit::Hearts),
            c(Rank::Ace, Suit::Hearts),
        ];
        assert_eq!(
            best_holdem_hand(hole, &board).unwrap().rank.category,
            Category::StraightFlush
        );
        assert_eq!(
            best_holdem_hand(hole, &board[..4]),
            Err(EvalError::IncompleteBoard)
        );
    }
    #[test]
    fn invalid_action_is_atomic_and_public_view_hides_holes() {
        let mut g = game_two();
        g.start_hand(full_deck()).unwrap();
        let actor = g.current_actor().unwrap().unwrap();
        let before = g.public_view(None).unwrap();
        assert_eq!(
            g.apply_action(actor, Action::Check),
            Err(GameError::IllegalAction)
        );
        let after = g.public_view(None).unwrap();
        assert_eq!(before.pot, after.pot);
        assert_eq!(before.actor, after.actor);
        assert!(after.players.iter().all(|p| p.hole_cards.is_none()));
        assert!(g
            .public_view(Some(actor))
            .unwrap()
            .players
            .iter()
            .find(|p| p.id == actor)
            .unwrap()
            .hole_cards
            .is_some());
    }
    #[test]
    fn heads_up_check_through_completes_and_conserves_chips() {
        let mut g = game_two();
        g.start_hand(full_deck()).unwrap();
        let button = g.current_actor().unwrap().unwrap();
        assert_eq!(button, PlayerId(1));
        g.apply_action(button, Action::Call).unwrap();
        let bb = g.current_actor().unwrap().unwrap();
        assert_eq!(bb, PlayerId(2));
        g.apply_action(bb, Action::Check).unwrap();
        for _ in 0..3 {
            let a = g.current_actor().unwrap().unwrap();
            g.apply_action(a, Action::Check).unwrap();
            let b = g.current_actor().unwrap().unwrap();
            g.apply_action(b, Action::Check).unwrap();
        }
        assert!(g.last_result().is_some());
        assert_eq!(g.players().iter().map(|p| p.stack.0).sum::<u64>(), 200);
        assert_eq!(
            g.last_result()
                .unwrap()
                .awards
                .iter()
                .map(|a| a.amount.0)
                .sum::<u64>(),
            4
        );
    }
    #[test]
    fn folds_award_the_pot() {
        let mut g = game_two();
        g.start_hand(full_deck()).unwrap();
        let button = g.current_actor().unwrap().unwrap();
        g.apply_action(button, Action::Fold).unwrap();
        assert_eq!(
            g.last_result().unwrap().awards[0].winners,
            vec![PlayerId(2)]
        );
        assert_eq!(g.players().iter().map(|p| p.stack.0).sum::<u64>(), 200);
    }
    #[test]
    fn short_all_in_raise_does_not_reopen_prior_raiser() {
        let mut g = Game::new(HoldemRules {
            small_blind: Chips(1),
            big_blind: Chips(2),
        })
        .unwrap();
        for (id, seat, stack) in [(1, 1, 100), (2, 2, 8), (3, 3, 100)] {
            g.add_player(Player {
                id: PlayerId(id),
                seat,
                stack: Chips(stack),
            })
            .unwrap();
        }
        g.start_hand(full_deck()).unwrap();
        let first = g.current_actor().unwrap().unwrap();
        assert_eq!(first, PlayerId(1));
        g.apply_action(first, Action::RaiseTo { total: Chips(6) })
            .unwrap();
        let short = g.current_actor().unwrap().unwrap();
        assert_eq!(short, PlayerId(2));
        g.apply_action(short, Action::AllIn).unwrap();
        let big_blind = g.current_actor().unwrap().unwrap();
        assert_eq!(big_blind, PlayerId(3));
        g.apply_action(big_blind, Action::Call).unwrap();
        let prior_raiser = g.current_actor().unwrap().unwrap();
        assert_eq!(prior_raiser, first);
        assert_eq!(
            g.legal_actions_for_current_player().unwrap().min_raise_to,
            None
        );
        assert_eq!(
            g.apply_action(prior_raiser, Action::RaiseTo { total: Chips(20) }),
            Err(GameError::IllegalAction)
        );
        g.apply_action(prior_raiser, Action::Call).unwrap();
    }
    #[test]
    fn all_in_runout_builds_side_pots_and_preserves_chips() {
        let mut g = Game::new(HoldemRules {
            small_blind: Chips(1),
            big_blind: Chips(2),
        })
        .unwrap();
        for (id, seat, stack) in [(1, 1, 10), (2, 2, 20), (3, 3, 30)] {
            g.add_player(Player {
                id: PlayerId(id),
                seat,
                stack: Chips(stack),
            })
            .unwrap();
        }
        g.start_hand(full_deck()).unwrap();
        for id in [1, 2] {
            let actor = g.current_actor().unwrap().unwrap();
            assert_eq!(actor, PlayerId(id));
            g.apply_action(actor, Action::AllIn).unwrap();
            assert_eq!(g.current_actor().unwrap(), Some(PlayerId(id + 1)));
        }
        let last = g.current_actor().unwrap().unwrap();
        assert_eq!(last, PlayerId(3));
        g.apply_action(last, Action::Call).unwrap();
        let result = g.last_result().unwrap();
        assert_eq!(
            result.awards.iter().map(|p| p.amount.0).collect::<Vec<_>>(),
            vec![30, 20]
        );
        assert_eq!(result.awards.iter().map(|p| p.amount.0).sum::<u64>(), 50);
        assert_eq!(g.players().iter().map(|p| p.stack.0).sum::<u64>(), 60);
    }
}
