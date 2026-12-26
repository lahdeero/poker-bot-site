use std::collections::BTreeMap;

use crate::cards::{validate_unique, Card};
use crate::error::EvalError;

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

fn sorted_descending(mut ranks: Vec<u8>) -> Vec<u8> {
    ranks.sort_unstable_by(|a, b| b.cmp(a));
    ranks
}

pub fn evaluate_five(cards: [Card; 5]) -> Result<HandRank, EvalError> {
    validate_unique(&cards)?;
    let flush = cards.iter().all(|c| c.suit == cards[0].suit);

    let mut counts = BTreeMap::<u8, u8>::new();
    for card in cards {
        *counts.entry(card.rank.value()).or_default() += 1;
    }
    let mut groups: Vec<(u8, u8)> = counts.iter().map(|(&rank, &count)| (count, rank)).collect();
    groups.sort_by(|a, b| b.cmp(a));

    let all: Vec<u8> = cards.iter().map(|c| c.rank.value()).collect();
    let straight = straight_high(all.clone());
    let mut kickers = [0; 5];

    let category = if let Some(high) = straight.filter(|_| flush) {
        kickers[0] = high;
        Category::StraightFlush
    } else if groups[0].0 == 4 {
        kickers[0] = groups[0].1;
        kickers[1] = groups[1].1;
        Category::FourOfAKind
    } else if groups[0].0 == 3 && groups[1].0 == 2 {
        kickers[0] = groups[0].1;
        kickers[1] = groups[1].1;
        Category::FullHouse
    } else if flush {
        let sorted = sorted_descending(all);
        kickers.copy_from_slice(&sorted);
        Category::Flush
    } else if let Some(high) = straight {
        kickers[0] = high;
        Category::Straight
    } else if groups[0].0 == 3 {
        kickers[0] = groups[0].1;
        let rest: Vec<_> = groups.iter().skip(1).map(|g| g.1).collect();
        let sorted = sorted_descending(rest);
        kickers[1..3].copy_from_slice(&sorted);
        Category::ThreeOfAKind
    } else if groups[0].0 == 2 && groups[1].0 == 2 {
        kickers[0] = groups[0].1.max(groups[1].1);
        kickers[1] = groups[0].1.min(groups[1].1);
        kickers[2] = groups[2].1;
        Category::TwoPair
    } else if groups[0].0 == 2 {
        kickers[0] = groups[0].1;
        let rest: Vec<_> = groups.iter().skip(1).map(|g| g.1).collect();
        let sorted = sorted_descending(rest);
        kickers[1..4].copy_from_slice(&sorted);
        Category::OnePair
    } else {
        let sorted = sorted_descending(all);
        kickers.copy_from_slice(&sorted);
        Category::HighCard
    };

    Ok(HandRank { category, kickers })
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
