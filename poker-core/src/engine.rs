use std::collections::{BTreeSet, HashMap, HashSet};

use crate::betting::{current_bet, legal_for, Action, LegalActions};
use crate::cards::{validate_unique, Card};
use crate::chips::Chips;
use crate::error::GameError;
use crate::evaluator::{HandRank, PokerVariant, TexasHoldem};
use crate::events::Event;
use crate::player::{HandId, PlayerId};
use crate::state::{Game, HandResult, HandState, PotAward, SeatHand, Street};

impl Game {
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
        let heads_up = self.players.iter().filter(|p| p.stack.0 > 0).count() == 2;
        let button = self.select_button(&order)?;
        self.button = Some(self.player(button)?.seat);
        let sb = self.small_blind_seat(button, &order, heads_up);
        let bb = self.next_with_stack(&order, sb);
        let id = HandId(self.next_hand);
        self.next_hand += 1;
        let mut seats = self.initial_seats();
        let mut events = vec![Event::HandStarted {
            hand_id: id,
            button,
        }];
        events.extend(self.post_blinds(&mut seats, sb, bb)?);
        let (holes, cursor) =
            self.deal_hole_cards(&order, button, &seats, &deck, heads_up, &mut events);
        let actor = self.initial_actor(&order, button, bb, &seats, heads_up);
        let pending = self.initial_pending(&seats);

        self.hand = Some(HandState {
            id,
            button,
            street: Street::Preflop,
            board: Vec::new(),
            holes,
            deck,
            cursor,
            seats,
            actor: Some(actor),
            pending,
            acted: HashSet::new(),
            last_full_raise: self.rules.big_blind.0,
        });
        self.last_result = None;
        if self.hand.as_ref().is_some_and(|h| h.pending.is_empty()) {
            self.progress(&mut events)?;
        }
        Ok(events)
    }

    fn select_button(&self, order: &[PlayerId]) -> Result<PlayerId, GameError> {
        let previous = match self.button {
            None => *order.last().unwrap(),
            Some(seat) => self
                .players
                .iter()
                .find(|p| p.seat == seat)
                .map(|p| p.id)
                .unwrap_or(*order.last().unwrap()),
        };
        Ok(self.next_with_stack(order, previous))
    }

    fn small_blind_seat(&self, button: PlayerId, order: &[PlayerId], heads_up: bool) -> PlayerId {
        if heads_up {
            button
        } else {
            self.next_with_stack(order, button)
        }
    }

    fn initial_seats(&self) -> HashMap<PlayerId, SeatHand> {
        self.players
            .iter()
            .map(|p| {
                (
                    p.id,
                    SeatHand {
                        street: 0,
                        total: 0,
                        folded: p.stack.0 == 0,
                        all_in: p.stack.0 == 0,
                    },
                )
            })
            .collect()
    }

    fn post_blinds(
        &mut self,
        seats: &mut HashMap<PlayerId, SeatHand>,
        sb: PlayerId,
        bb: PlayerId,
    ) -> Result<Vec<Event>, GameError> {
        let mut events = Vec::new();
        for (player, big) in [(sb, false), (bb, true)] {
            let blind = if big {
                self.rules.big_blind.0
            } else {
                self.rules.small_blind.0
            };
            let amount = blind.min(self.player(player)?.stack.0);
            self.player_mut(player)?.stack.0 -= amount;
            let seat = seats.get_mut(&player).unwrap();
            seat.street += amount;
            seat.total += amount;
            seat.all_in = self.player(player)?.stack.0 == 0;
            events.push(Event::BlindPosted {
                player,
                amount: Chips(amount),
                big,
            });
        }
        Ok(events)
    }

    fn initial_actor(
        &self,
        order: &[PlayerId],
        button: PlayerId,
        bb: PlayerId,
        seats: &HashMap<PlayerId, SeatHand>,
        heads_up: bool,
    ) -> PlayerId {
        let mut actor = if heads_up {
            button
        } else {
            self.next_with_stack(order, bb)
        };
        let has_cards = !seats[&actor].folded;
        let can_act = has_cards && !seats[&actor].all_in;
        if !can_act {
            for _ in 0..order.len() {
                actor = Self::next_in(order, actor);
                let can_act = !seats[&actor].folded && !seats[&actor].all_in;
                if can_act {
                    break;
                }
            }
        }
        actor
    }

    fn initial_pending(&self, seats: &HashMap<PlayerId, SeatHand>) -> HashSet<PlayerId> {
        seats
            .iter()
            .filter_map(|(id, seat)| (!seat.all_in && !seat.folded).then_some(*id))
            .collect()
    }

    fn deal_hole_cards(
        &self,
        order: &[PlayerId],
        button: PlayerId,
        seats: &HashMap<PlayerId, SeatHand>,
        deck: &[Card],
        heads_up: bool,
        events: &mut Vec<Event>,
    ) -> (HashMap<PlayerId, [Card; 2]>, usize) {
        let first = if heads_up {
            button
        } else {
            Self::next_in(order, button)
        };
        let recipients: Vec<_> = (0..order.len())
            .map(|n| {
                let mut p = first;
                for _ in 0..n {
                    p = Self::next_in(order, p);
                }
                p
            })
            .filter(|p| !seats[p].folded)
            .collect();
        let mut holes = HashMap::new();
        // Deal one card around the table, then the second card around the table.
        for (index, player) in recipients.iter().enumerate() {
            holes.insert(*player, [deck[index], deck[recipients.len() + index]]);
            events.push(Event::CardsDealt { player: *player });
        }
        (holes, recipients.len() * 2)
    }

    /// Apply exactly one action. Rejected actions leave the complete game unchanged.
    pub fn apply_action(
        &mut self,
        actor: PlayerId,
        action: Action,
    ) -> Result<Vec<Event>, GameError> {
        let snapshot = self.clone();
        match self.apply_action_inner(actor, action) {
            Ok(events) => Ok(events),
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
        let stack = self.player(actor)?.stack.0;
        let legal = legal_for(h, stack, actor);
        let prior_bet = current_bet(h);
        let prior_actor_street = h.seats[&actor].street;
        let (target, fold) =
            self.resolve_action(action, prior_actor_street, prior_bet, stack, &legal)?;
        let paid = target.saturating_sub(prior_actor_street);
        if paid > stack {
            return Err(GameError::IllegalAction);
        }
        self.player_mut(actor)?.stack.0 -= paid;
        let is_all_in = self.player(actor)?.stack.0 == 0;
        self.record_action(actor, target, paid, fold, is_all_in)?;

        let mut events = vec![Event::ActionTaken {
            player: actor,
            action,
            paid: Chips(paid),
            total: Chips(target),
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

    fn resolve_action(
        &self,
        action: Action,
        prior_actor_street: u64,
        prior_bet: u64,
        stack: u64,
        legal: &LegalActions,
    ) -> Result<(u64, bool), GameError> {
        let max = prior_actor_street
            .checked_add(stack)
            .ok_or(GameError::AmountOverflow)?;
        let last_full_raise = self.hand()?.last_full_raise;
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
                    && (total.0 >= prior_bet.saturating_add(last_full_raise) || total.0 == max) =>
            {
                (total.0, false, true)
            }
            Action::AllIn if max > prior_actor_street => (max, false, max > prior_bet),
            _ => return Err(GameError::IllegalAction),
        };
        if raise && legal.max_raise_to.is_none() {
            return Err(GameError::IllegalAction);
        }
        Ok((target, fold))
    }

    fn record_action(
        &mut self,
        actor: PlayerId,
        target: u64,
        paid: u64,
        fold: bool,
        is_all_in: bool,
    ) -> Result<(), GameError> {
        let h = self.hand_mut()?;
        let prior_bet = current_bet(h);
        let seat = h.seats.get_mut(&actor).unwrap();
        seat.street = target;
        seat.total = seat
            .total
            .checked_add(paid)
            .ok_or(GameError::AmountOverflow)?;
        seat.all_in = is_all_in;
        if fold {
            seat.folded = true;
        }
        h.pending.remove(&actor);
        h.acted.insert(actor);
        let new_bet = current_bet(h);
        if new_bet > prior_bet {
            let size = new_bet - prior_bet;
            if size >= h.last_full_raise {
                h.last_full_raise = size;
                h.acted.clear();
                h.acted.insert(actor);
                h.pending = h
                    .seats
                    .iter()
                    .filter_map(|(id, s)| (*id != actor && !s.folded && !s.all_in).then_some(*id))
                    .collect();
            } else {
                for (id, s) in &h.seats {
                    if *id != actor && !s.folded && !s.all_in && s.street < new_bet {
                        h.pending.insert(*id);
                    }
                }
            }
        }
        Ok(())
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
                self.award_fold_win(alive[0], amount, id, events)?;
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
                for seat in h.seats.values_mut() {
                    seat.street = 0;
                }
                h.pending = h
                    .seats
                    .iter()
                    .filter_map(|(id, s)| (!s.folded && !s.all_in).then_some(*id))
                    .collect();
                h.acted.clear();
                h.last_full_raise = big_blind;
                h.actor = None;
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

    fn award_fold_win(
        &mut self,
        winner: PlayerId,
        amount: u64,
        id: HandId,
        events: &mut Vec<Event>,
    ) -> Result<(), GameError> {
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
        Ok(())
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
            let (street, count) = match self.hand()?.board.len() {
                0 => (Street::Flop, 3),
                3 => (Street::Turn, 1),
                4 => (Street::River, 1),
                _ => (Street::Showdown, 0),
            };
            if count > 0 {
                self.deal_board(count)?;
                self.hand_mut()?.street = street;
                events.push(Event::StreetAdvanced { street });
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
        for level in levels {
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
            let winners = self.winners_for(&h, eligible, &mut ranks)?;
            let ordered = self.award_order(&h, &winners);
            let share = amount / (winners.len() as u64);
            let remainder = amount % (winners.len() as u64);
            for (i, id) in ordered.iter().enumerate() {
                let chips = share + u64::from((i as u64) < remainder);
                let stack = self
                    .player(*id)?
                    .stack
                    .0
                    .checked_add(chips)
                    .ok_or(GameError::AmountOverflow)?;
                self.player_mut(*id)?.stack.0 = stack;
            }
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

    fn winners_for(
        &self,
        h: &HandState,
        eligible: Vec<PlayerId>,
        ranks: &mut HashMap<PlayerId, HandRank>,
    ) -> Result<Vec<PlayerId>, GameError> {
        if eligible.len() == 1 {
            return Ok(eligible);
        }
        let mut best = None;
        let mut winners = Vec::new();
        for id in eligible {
            let rank = TexasHoldem::evaluate(h.holes[&id], &h.board)
                .map_err(|_| GameError::InvalidBoard)?
                .rank;
            ranks.insert(id, rank);
            match best {
                None => {
                    best = Some(rank);
                    winners = vec![id];
                }
                Some(current) if rank > current => {
                    best = Some(rank);
                    winners = vec![id];
                }
                Some(current) if rank == current => winners.push(id),
                _ => {}
            }
        }
        Ok(winners)
    }

    fn award_order(&self, h: &HandState, winners: &[PlayerId]) -> Vec<PlayerId> {
        let all: Vec<_> = self.players.iter().map(|p| p.id).collect();
        let mut result = Vec::new();
        let mut id = h.button;
        for _ in 0..all.len() {
            id = Self::next_in(&all, id);
            if winners.contains(&id) {
                result.push(id);
            }
        }
        result
    }
}
