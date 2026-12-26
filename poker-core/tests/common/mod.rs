#![allow(dead_code)]

use std::collections::HashSet;

use poker_core::{Card, Chips, Game, HoldemRules, Player, PlayerId, Rank, Suit};

pub fn c(rank: Rank, suit: Suit) -> Card {
    Card::new(rank, suit)
}

pub fn standard_rules() -> HoldemRules {
    HoldemRules {
        small_blind: Chips(1),
        big_blind: Chips(2),
    }
}

pub fn full_deck() -> Vec<Card> {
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

pub fn game_with_stacks(stacks: &[u64]) -> Game {
    let mut game = Game::new(standard_rules()).expect("valid rules");
    for (index, stack) in stacks.iter().copied().enumerate() {
        game.add_player(Player {
            id: PlayerId((index + 1) as u64),
            seat: (index + 1) as u16,
            stack: Chips(stack),
        })
        .expect("valid player");
    }
    game
}

pub fn heads_up(stacks: (u64, u64)) -> Game {
    game_with_stacks(&[stacks.0, stacks.1])
}

pub fn three_handed(stacks: (u64, u64, u64)) -> Game {
    game_with_stacks(&[stacks.0, stacks.1, stacks.2])
}

/// Builds a unique 52-card deck whose first cards match the requested holes
/// and board for the given recipients in dealing order.
pub fn rigged_deck(
    deal_order: &[PlayerId],
    holes: &[(PlayerId, [Card; 2])],
    board: &[Card],
) -> Vec<Card> {
    let player_count = deal_order.len();
    assert!(board.len() <= 5);
    let mut deck: Vec<Option<Card>> = vec![None; 52];
    let mut assigned = HashSet::new();

    for (index, player) in deal_order.iter().enumerate() {
        let hole = holes
            .iter()
            .find(|(id, _)| id == player)
            .unwrap_or_else(|| panic!("missing hole cards for {player:?}"))
            .1;
        for (slot, card) in [(index, hole[0]), (player_count + index, hole[1])] {
            assert!(assigned.insert(card), "duplicate rigged card {card:?}");
            deck[slot] = Some(card);
        }
    }
    for (offset, card) in board.iter().copied().enumerate() {
        let slot = player_count * 2 + offset;
        assert!(assigned.insert(card), "duplicate rigged card {card:?}");
        deck[slot] = Some(card);
    }

    let mut remaining = full_deck()
        .into_iter()
        .filter(|card| !assigned.contains(card))
        .collect::<Vec<_>>()
        .into_iter();
    deck.into_iter()
        .map(|slot| slot.unwrap_or_else(|| remaining.next().expect("enough filler cards")))
        .collect()
}

pub fn stack_sum(game: &Game) -> u64 {
    game.players().iter().map(|p| p.stack.0).sum()
}
