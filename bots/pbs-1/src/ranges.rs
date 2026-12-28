//! Preflop hand abstraction, mixed-range thresholds, and Bayesian range
//! weights for live opponents. Ranges are learned from public actions and
//! opponent profiles; no opponent hidden cards or names are used.

use poker_core::Card;
use std::sync::OnceLock;

use crate::card::{card_id, rank_of, suit_of};
use crate::hand_info;
use crate::opponent::{OpponentHistory, Profile};

pub const COMBO_COUNT: usize = 1326;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HandClass {
    pub high: u8,
    pub low: u8,
    pub suited: bool,
    pub pair: bool,
}

impl HandClass {
    pub fn from_cards(cards: [u8; 2]) -> Self {
        let r1 = rank_of(cards[0]);
        let r2 = rank_of(cards[1]);
        let (high, low) = if r1 >= r2 { (r1, r2) } else { (r2, r1) };
        Self {
            high,
            low,
            suited: suit_of(cards[0]) == suit_of(cards[1]),
            pair: high == low,
        }
    }

    pub fn from_poker_cards(cards: [Card; 2]) -> Self {
        Self::from_cards([card_id(cards[0]), card_id(cards[1])])
    }

    pub fn label(self) -> String {
        let char_for = |rank: u8| match rank {
            0 => '2',
            1 => '3',
            2 => '4',
            3 => '5',
            4 => '6',
            5 => '7',
            6 => '8',
            7 => '9',
            8 => 'T',
            9 => 'J',
            10 => 'Q',
            11 => 'K',
            12 => 'A',
            _ => '?',
        };
        if self.pair {
            format!("{}{}", char_for(self.high), char_for(self.low))
        } else if self.suited {
            format!("{}{}s", char_for(self.high), char_for(self.low))
        } else {
            format!("{}{}o", char_for(self.high), char_for(self.low))
        }
    }

    pub fn is_broadway(self) -> bool {
        !self.pair && self.low >= 8
    }

    pub fn is_suited_connector(self) -> bool {
        !self.pair && self.suited && self.high - self.low == 1 && self.high <= 10
    }

    pub fn is_suited_ace(self) -> bool {
        !self.pair && self.suited && self.high == 12
    }

    pub fn is_medium_pair(self) -> bool {
        self.pair && self.high >= 4 && self.high <= 9
    }
}

/// Preflop strength score. Higher is stronger; calibrated with playability
/// (pairs, broadways, suitedness, connectivity, wheel aces).
pub fn preflop_score(class: HandClass) -> f64 {
    let high = class.high as f64;
    let low = class.low as f64;
    if class.pair {
        return 46.0 + high * 3.0;
    }
    let mut score = 9.0 + high * 3.0 + low * 1.6;
    let gap = class.high - class.low;
    score += match gap {
        1 => 6.0,
        2 => 3.5,
        3 => 1.5,
        4 => 0.0,
        _ => -1.5 * (gap as f64 - 4.0),
    };
    if class.suited {
        score += 6.5;
    }
    if class.high >= 8 && class.low >= 8 {
        score += 3.0;
    }
    if class.high == 12 && class.low <= 3 {
        score += 6.0;
    }
    score
}

fn all_scores_descending() -> &'static Vec<f64> {
    static SCORES: OnceLock<Vec<f64>> = OnceLock::new();
    SCORES.get_or_init(|| {
        let mut scores = Vec::with_capacity(COMBO_COUNT);
        for a in 0..52u8 {
            for b in (a + 1)..52u8 {
                scores.push(preflop_score(HandClass::from_cards([a, b])));
            }
        }
        scores.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        scores
    })
}

/// Fraction of all 1,326 combos at least as strong as this class (top = small).
pub fn top_fraction(class: HandClass) -> f64 {
    let score = preflop_score(class);
    let scores = all_scores_descending();
    let count = scores
        .iter()
        .take_while(|candidate| **candidate >= score - 1e-9)
        .count();
    (count.max(1) as f64) / (COMBO_COUNT as f64)
}

pub fn top_fraction_ids(cards: [u8; 2]) -> f64 {
    top_fraction(HandClass::from_cards(cards))
}

#[derive(Clone, Copy, Debug)]
pub struct Combo {
    pub cards: [u8; 2],
    pub class: HandClass,
    pub top: f64,
}

pub fn all_combos() -> &'static Vec<Combo> {
    static COMBOS: OnceLock<Vec<Combo>> = OnceLock::new();
    COMBOS.get_or_init(|| {
        let mut combos = Vec::with_capacity(COMBO_COUNT);
        for a in 0..52u8 {
            for b in (a + 1)..52u8 {
                let class = HandClass::from_cards([a, b]);
                combos.push(Combo {
                    cards: [a, b],
                    class,
                    top: top_fraction(class),
                });
            }
        }
        combos
    })
}

/// Smooth top-percentile membership probability, used for mixed blueprint
/// ranges and for range likelihoods from observed actions.
pub fn soft_top(top: f64, width: f64, sharpness: f64) -> f64 {
    let x = (top - width) * sharpness;
    1.0 / (1.0 + x.exp())
}

/// Build a weighted preflop + postflop opponent range. Weights are relative
/// likelihoods for cards the opponent could hold; known own/board cards are
/// excluded. The caller samples this distribution with `equity`.
pub fn build_opponent_range(
    own_cards: [u8; 2],
    board: &[u8],
    history: &OpponentHistory,
    profile: &Profile,
) -> Vec<(u8, u8, f64)> {
    let mut known = [false; 52];
    known[own_cards[0] as usize] = true;
    known[own_cards[1] as usize] = true;
    for card in board {
        known[*card as usize] = true;
    }

    let vpip = profile.vpip();
    let pfr = profile.pfr();
    let looseness = ((vpip - 0.35) / 0.35).clamp(-0.6, 0.9);
    let aggression_profile = profile.bluff_floor();

    let postflop_events =
        history.postflop_aggressive + history.postflop_calls + history.postflop_checks;
    let mut entries = Vec::with_capacity(COMBO_COUNT);
    let mut total = 0.0;

    for combo in all_combos() {
        if known[combo.cards[0] as usize] || known[combo.cards[1] as usize] {
            continue;
        }
        let top = combo.top;
        let mut weight = if !history.acted_preflop {
            1.0
        } else if history.preflop_raises >= 3 {
            let width = (0.035 * (1.0 + 0.35 * looseness)).clamp(0.018, 0.09);
            soft_top(top, width, 28.0) + 0.004
        } else if history.preflop_raises == 2 {
            let width =
                ((0.085 + 0.25 * (pfr - 0.15)) * (1.0 + 0.35 * looseness)).clamp(0.045, 0.18);
            soft_top(top, width, 22.0) + 0.008
        } else if history.preflop_raises == 1 {
            let base_width = 0.30 + 0.55 * (pfr - 0.20) + 0.18 * looseness;
            let width = base_width.clamp(0.12, 0.60);
            soft_top(top, width, 14.0) + 0.012
        } else if history.preflop_limped {
            let handle = 0.30 + 0.70 * soft_top(top, 0.48, 11.0);
            let trap_suppression = if top < 0.06 { 0.25 } else { 1.0 };
            handle * trap_suppression
        } else if history.preflop_calls > 0 {
            let handle = 0.35 + 0.65 * soft_top(top, 0.45, 12.0);
            handle
        } else if history.preflop_checked {
            1.0 - 0.82 * soft_top(top, 0.085, 24.0)
        } else {
            1.0
        };

        if board.len() >= 3 && postflop_events > 0 {
            let strength = hand_info::quick_strength(combo.cards, board);
            let base_floor = aggression_profile.clamp(0.06, 0.50);
            if history.postflop_aggressive > 0 {
                let (floor_scale, exponent) = match board.len() {
                    0..=3 => (0.55, 2.0),
                    4 => (0.32, 2.6),
                    _ => (0.18, 3.2),
                };
                let aggressive_floor = (base_floor * floor_scale).clamp(0.015, 0.16);
                let strength_weight =
                    aggressive_floor + (1.0 - aggressive_floor) * strength.powf(exponent);
                weight *= strength_weight.powf(history.postflop_aggressive.min(3) as f64);
            }
            if history.postflop_calls > 0 {
                let call_floor = (base_floor * 0.40).clamp(0.03, 0.20);
                let call_weight = call_floor + (1.0 - call_floor) * strength.powf(2.1);
                weight *= call_weight.powf(history.postflop_calls.min(3) as f64);
            }
            if history.postflop_checks > 0 {
                let check_weight = (1.05 - 0.22 * strength).clamp(0.55, 1.10);
                weight *= check_weight;
            }
        }

        weight = weight.max(0.0015);
        if weight.is_finite() {
            entries.push((combo.cards[0], combo.cards[1], weight));
            total += weight;
        }
    }

    if total <= 0.0 {
        // Should be unreachable because of the weight floor, but keep a safe
        // uniform fallback over remaining cards.
        for a in 0..52u8 {
            if known[a as usize] {
                continue;
            }
            for b in (a + 1)..52u8 {
                if known[b as usize] {
                    continue;
                }
                entries.push((a, b, 1.0));
            }
        }
    }
    entries
}

/// Uniform range over all combos that do not collide with known cards.
pub fn uniform_range(own_cards: [u8; 2], board: &[u8]) -> Vec<(u8, u8, f64)> {
    let mut known = [false; 52];
    known[own_cards[0] as usize] = true;
    known[own_cards[1] as usize] = true;
    for card in board {
        known[*card as usize] = true;
    }
    let mut entries = Vec::new();
    for a in 0..52u8 {
        if known[a as usize] {
            continue;
        }
        for b in (a + 1)..52u8 {
            if known[b as usize] {
                continue;
            }
            entries.push((a, b, 1.0));
        }
    }
    entries
}

/// Canonical 0..168 index for CFR blueprint tables: 0..12 pairs, 13..90
/// suited non-pairs, 91..168 offsuit non-pairs (high rank descending).
pub fn class_index(class: HandClass) -> usize {
    if class.pair {
        return class.high as usize;
    }
    let high = class.high as usize;
    // Number of ordered non-equal rank pairs with the same high rank.
    let offset = if class.suited { 13 } else { 13 + 78 };
    let before = high * high.saturating_sub(1) / 2;
    offset + before + class.low as usize
}

pub fn class_from_index(index: usize) -> HandClass {
    if index < 13 {
        return HandClass {
            high: index as u8,
            low: index as u8,
            suited: false,
            pair: true,
        };
    }
    let (suited, local) = if index < 13 + 78 {
        (true, index - 13)
    } else {
        (false, index - (13 + 78))
    };
    let mut remaining = local;
    for high in 1..13usize {
        if remaining < high {
            return HandClass {
                high: high as u8,
                low: remaining as u8,
                suited,
                pair: false,
            };
        }
        remaining -= high;
    }
    HandClass {
        high: 12,
        low: 11,
        suited,
        pair: false,
    }
}

pub fn combo_count(class: HandClass) -> f64 {
    if class.pair {
        6.0
    } else if class.suited {
        4.0
    } else {
        12.0
    }
}

/// Representative concrete combos for a class, used only by the offline
/// blueprint trainer to sample suit/board equity.
pub fn class_combos(class: HandClass) -> Vec<(u8, u8)> {
    let mut combos = Vec::new();
    for combo in all_combos() {
        if combo.class == class {
            combos.push((combo.cards[0], combo.cards[1]));
        }
    }
    combos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_ordering_is_sensible() {
        let cards = |a: &str, b: &str| {
            [
                card_id(crate::card::parse_card_code(a).unwrap()),
                card_id(crate::card::parse_card_code(b).unwrap()),
            ]
        };
        let aa = top_fraction_ids(cards("As", "Ah"));
        let kk = top_fraction_ids(cards("Ks", "Kh"));
        let aks = top_fraction_ids(cards("As", "Ks"));
        let t9s = top_fraction_ids(cards("Ts", "9s"));
        let seven_two = top_fraction_ids(cards("7s", "2d"));
        assert!(aa < kk);
        assert!(aks < t9s);
        assert!(t9s < seven_two);
        assert!(aa < 0.02);
        assert!(seven_two > 0.8);
    }

    #[test]
    fn class_index_round_trips_all_169_classes() {
        let mut total_combos = 0.0;
        for index in 0..169 {
            let class = class_from_index(index);
            assert_eq!(class_index(class), index);
            total_combos += combo_count(class);
        }
        assert!((total_combos - 1326.0).abs() < 1e-9);
    }

    #[test]
    fn top_fraction_is_monotone_in_score() {
        assert!(
            top_fraction(HandClass {
                high: 12,
                low: 12,
                suited: false,
                pair: true
            }) < top_fraction(HandClass {
                high: 12,
                low: 11,
                suited: true,
                pair: false
            })
        );
    }
}
