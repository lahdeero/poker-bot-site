//! Preflop starting-hand scoring and percentile selection.
//!
//! The score is a simple reviewable heuristic (not solver-derived) based on
//! pair rank, high-card strength, suitedness, and connectivity.

use poker_core::{Card, Rank};
use std::sync::OnceLock;

use crate::config::PolicyConfig;

const COMBO_COUNT: usize = 1326;

fn rank_value(rank: Rank) -> i32 {
    rank as i32
}

/// A higher score means a stronger starting hand. Pair scores sit on the same
/// scale as unpaired scores so one percentile cut can be used at every seat.
pub fn score(hole: [Card; 2]) -> i32 {
    let a = rank_value(hole[0].rank);
    let b = rank_value(hole[1].rank);
    let (r1, r2) = if a >= b { (a, b) } else { (b, a) };
    let suited = hole[0].suit == hole[1].suit;
    if r1 == r2 {
        return 38 + (r1 - 2) * 2;
    }
    let mut value = 2 * r1 + r2;
    if suited {
        value += 8;
    }
    let gap = r1 - r2 - 1;
    value += match gap {
        0 => 5,
        1 => 3,
        2 => 1,
        3 => 0,
        _ => -2,
    };
    if r1 >= 10 && r2 >= 10 {
        value += 3;
    }
    value
}

fn all_scores_descending() -> &'static Vec<i32> {
    static SCORES: OnceLock<Vec<i32>> = OnceLock::new();
    SCORES.get_or_init(|| {
        let mut ranks = Vec::with_capacity(13);
        for rank in [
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
        ] {
            ranks.push(rank);
        }
        let suits = [
            poker_core::Suit::Clubs,
            poker_core::Suit::Diamonds,
            poker_core::Suit::Hearts,
            poker_core::Suit::Spades,
        ];
        let mut scores = Vec::with_capacity(COMBO_COUNT);
        for i in 0..52 {
            for j in (i + 1)..52 {
                let first = Card::new(ranks[i / 4], suits[i % 4]);
                let second = Card::new(ranks[j / 4], suits[j % 4]);
                scores.push(score([first, second]));
            }
        }
        scores.sort_unstable_by(|a, b| b.cmp(a));
        scores
    })
}

/// Minimum score that belongs to the top `fraction` of all 1326 holdings.
pub fn threshold_score(fraction: f64) -> i32 {
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction <= 0.0 {
        return i32::MAX;
    }
    let scores = all_scores_descending();
    let count = ((fraction * COMBO_COUNT as f64).ceil() as usize).clamp(1, COMBO_COUNT);
    scores[count - 1]
}

/// Fraction of all 1326 holdings at least as strong as this hand's score.
pub fn top_fraction(hole: [Card; 2]) -> f64 {
    let score = score(hole);
    let scores = all_scores_descending();
    let count = scores
        .iter()
        .take_while(|candidate| **candidate >= score)
        .count();
    count as f64 / COMBO_COUNT as f64
}

pub fn qualifies(hole: [Card; 2], fraction: f64) -> bool {
    score(hole) >= threshold_score(fraction)
}

/// Value-heavy three-bet tier. There is no bluff three-bet tier.
pub fn is_premium_three_bet(hole: [Card; 2], config: &PolicyConfig) -> bool {
    let a = rank_value(hole[0].rank);
    let b = rank_value(hole[1].rank);
    let (r1, r2) = if a >= b { (a, b) } else { (b, a) };
    if r1 == r2 {
        return r1 >= 11 || (r1 == 10 && config.premium.include_tt);
    }
    let ace_king = r1 == 14 && r2 == 13;
    let ace_queen = r1 == 14 && r2 == 12;
    ace_king || (ace_queen && config.premium.include_aq)
}

pub fn is_pair(hole: [Card; 2]) -> bool {
    hole[0].rank == hole[1].rank
}

pub fn is_suited(hole: [Card; 2]) -> bool {
    hole[0].suit == hole[1].suit
}

pub fn sorted_ranks(hole: [Card; 2]) -> (i32, i32) {
    let a = rank_value(hole[0].rank);
    let b = rank_value(hole[1].rank);
    if a >= b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Plain-language label for documentation and test failure messages.
pub fn describe(hole: [Card; 2]) -> String {
    let (r1, r2) = sorted_ranks(hole);
    let rank_char = |value: i32| match value {
        14 => "A",
        13 => "K",
        12 => "Q",
        11 => "J",
        10 => "T",
        2..=9 => ["2", "3", "4", "5", "6", "7", "8", "9"][(value - 2) as usize],
        _ => "?",
    };
    if r1 == r2 {
        format!("{}{}", rank_char(r1), rank_char(r2))
    } else if is_suited(hole) {
        format!("{}{}s", rank_char(r1), rank_char(r2))
    } else {
        format!("{}{}o", rank_char(r1), rank_char(r2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use poker_core::Suit;

    fn c(rank: Rank, suit: Suit) -> Card {
        Card::new(rank, suit)
    }

    #[test]
    fn premium_pairs_and_big_slick_rank_above_small_pairs() {
        let aa = score([c(Rank::Ace, Suit::Spades), c(Rank::Ace, Suit::Hearts)]);
        let kk = score([c(Rank::King, Suit::Spades), c(Rank::King, Suit::Hearts)]);
        let aks = score([c(Rank::Ace, Suit::Spades), c(Rank::King, Suit::Spades)]);
        let two_two = score([c(Rank::Two, Suit::Spades), c(Rank::Two, Suit::Hearts)]);
        let seven_three = score([c(Rank::Seven, Suit::Spades), c(Rank::Three, Suit::Hearts)]);
        assert!(aa > kk);
        assert!(kk >= aks);
        assert!(aks > two_two);
        assert!(two_two > seven_three);
    }

    #[test]
    fn suited_and_connected_hands_score_above_offsuit_trash() {
        let suited = score([c(Rank::Nine, Suit::Hearts), c(Rank::Eight, Suit::Hearts)]);
        let offsuit = score([c(Rank::Nine, Suit::Hearts), c(Rank::Eight, Suit::Clubs)]);
        let paired = score([c(Rank::Eight, Suit::Hearts), c(Rank::Eight, Suit::Clubs)]);
        assert!(suited > offsuit);
        assert!(paired > suited);
        assert!(
            top_fraction([c(Rank::Nine, Suit::Hearts), c(Rank::Eight, Suit::Hearts)])
                < top_fraction([c(Rank::Nine, Suit::Hearts), c(Rank::Eight, Suit::Clubs)])
        );
    }

    #[test]
    fn thresholds_are_monotone() {
        assert!(threshold_score(0.10) > threshold_score(0.50));
        assert!(threshold_score(0.50) > threshold_score(0.90));
        let count = all_scores_descending().len();
        assert_eq!(count, COMBO_COUNT);
    }

    #[test]
    fn default_premium_tier_is_jj_plus_and_ak_only() {
        let config = PolicyConfig::default();
        let hand = |a, sa, b, sb| [c(a, sa), c(b, sb)];
        assert!(is_premium_three_bet(
            hand(Rank::Jack, Suit::Hearts, Rank::Jack, Suit::Clubs),
            &config
        ));
        assert!(is_premium_three_bet(
            hand(Rank::Ace, Suit::Spades, Rank::King, Suit::Diamonds),
            &config
        ));
        assert!(!is_premium_three_bet(
            hand(Rank::Ten, Suit::Hearts, Rank::Ten, Suit::Clubs),
            &config
        ));
        assert!(!is_premium_three_bet(
            hand(Rank::Ace, Suit::Spades, Rank::Queen, Suit::Diamonds),
            &config
        ));

        let mut wider = config.clone();
        wider.premium.include_tt = true;
        wider.premium.include_aq = true;
        assert!(is_premium_three_bet(
            hand(Rank::Ten, Suit::Hearts, Rank::Ten, Suit::Clubs),
            &wider
        ));
        assert!(is_premium_three_bet(
            hand(Rank::Ace, Suit::Spades, Rank::Queen, Suit::Diamonds),
            &wider
        ));
    }
}
