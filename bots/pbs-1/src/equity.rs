//! Weighted opponent ranges and Monte Carlo equity using the fast internal
//! evaluator. Evaluations sample only from public information and ranges.

use crate::card::{eval_holdem, FULL_DECK};
use crate::rng::Rng;

#[derive(Clone, Debug)]
pub struct WeightedRange {
    pairs: Vec<(u8, u8)>,
    cdf: Vec<f64>,
    total: f64,
}

impl WeightedRange {
    pub fn new(entries: Vec<(u8, u8, f64)>) -> Self {
        let mut pairs = Vec::with_capacity(entries.len());
        let mut cdf = Vec::with_capacity(entries.len());
        let mut total = 0.0;
        for (a, b, weight) in entries {
            if !weight.is_finite() || weight <= 0.0 {
                continue;
            }
            total += weight;
            pairs.push((a, b));
            cdf.push(total);
        }
        Self { pairs, cdf, total }
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty() || self.total <= 0.0
    }

    fn sample(&self, rng: &mut Rng) -> Option<(u8, u8)> {
        if self.is_empty() {
            return None;
        }
        let target = rng.next_f64() * self.total;
        let mut lo = 0usize;
        let mut hi = self.cdf.len() - 1;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.cdf[mid] < target {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        Some(self.pairs[lo])
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EquityResult {
    pub equity: f64,
    pub samples: usize,
    pub wins: usize,
    pub ties: usize,
}

fn mask_add(mask: &mut u64, card: u8) {
    *mask |= 1u64 << card;
}

fn mask_has(mask: u64, card: u8) -> bool {
    mask & (1u64 << card) != 0
}

pub fn equity_vs_ranges(
    own: [u8; 2],
    board: &[u8],
    ranges: &[WeightedRange],
    samples: usize,
    rng: &mut Rng,
) -> EquityResult {
    if ranges.is_empty() {
        return EquityResult {
            equity: 1.0,
            samples: 0,
            wins: 0,
            ties: 0,
        };
    }
    let samples = samples.max(1);
    let board = &board[..board.len().min(5)];
    let board_needed = 5usize.saturating_sub(board.len());

    let mut base_mask = 0u64;
    mask_add(&mut base_mask, own[0]);
    mask_add(&mut base_mask, own[1]);
    for card in board {
        mask_add(&mut base_mask, *card);
    }

    let mut equity_sum = 0.0;
    let mut wins = 0usize;
    let mut ties = 0usize;
    let mut opponent_hands: Vec<[u8; 2]> = Vec::with_capacity(ranges.len());
    let mut full_board: Vec<u8> = Vec::with_capacity(5);

    for _ in 0..samples {
        let mut used = base_mask;
        opponent_hands.clear();
        let mut valid = true;
        for range in ranges {
            let mut hand = None;
            for _ in 0..24 {
                if let Some((a, b)) = range.sample(rng) {
                    if !mask_has(used, a) && !mask_has(used, b) {
                        hand = Some([a, b]);
                        break;
                    }
                } else {
                    break;
                }
            }
            let hand = match hand {
                Some(hand) => hand,
                None => {
                    // Fallback: sample uniformly from currently unused cards.
                    let available: Vec<u8> = FULL_DECK
                        .iter()
                        .copied()
                        .filter(|card| !mask_has(used, *card))
                        .collect();
                    if available.len() < 2 {
                        valid = false;
                        break;
                    }
                    let i = rng.below(available.len());
                    let mut j = rng.below(available.len() - 1);
                    if j >= i {
                        j += 1;
                    }
                    [available[i], available[j]]
                }
            };
            mask_add(&mut used, hand[0]);
            mask_add(&mut used, hand[1]);
            opponent_hands.push(hand);
        }
        if !valid {
            continue;
        }

        // Sample the missing community cards without replacement.
        full_board.clear();
        full_board.extend_from_slice(board);
        if board_needed > 0 {
            let mut available: Vec<u8> = FULL_DECK
                .iter()
                .copied()
                .filter(|card| !mask_has(used, *card))
                .collect();
            for _ in 0..board_needed {
                if available.is_empty() {
                    valid = false;
                    break;
                }
                let pick = rng.below(available.len());
                let card = available.swap_remove(pick);
                full_board.push(card);
            }
        }
        if !valid || full_board.len() != 5 {
            continue;
        }

        let own_score = eval_holdem(own, &full_board);
        let mut best = own_score;
        let mut tied = 1usize;
        for hand in &opponent_hands {
            let score = eval_holdem(*hand, &full_board);
            if score > best {
                best = score;
                tied = 1;
            } else if score == best {
                tied += 1;
            }
        }
        if own_score == best {
            if tied == 1 {
                wins += 1;
                equity_sum += 1.0;
            } else {
                ties += 1;
                equity_sum += 1.0 / tied as f64;
            }
        }
    }

    let effective_samples = samples.max(1);
    EquityResult {
        equity: (equity_sum / effective_samples as f64).clamp(0.0, 1.0),
        samples,
        wins,
        ties,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{card_id, parse_card_code, FULL_DECK};
    use crate::rng::mix_seed;

    fn ids(a: &str, b: &str) -> [u8; 2] {
        [
            card_id(parse_card_code(a).unwrap()),
            card_id(parse_card_code(b).unwrap()),
        ]
    }

    #[test]
    fn aces_beat_kings_preflop() {
        let aa = ids("As", "Ah");
        let kings = ids("Ks", "Kh");
        let mut entries = Vec::new();
        for i in 0..FULL_DECK.len() {
            for j in (i + 1)..FULL_DECK.len() {
                let a = FULL_DECK[i];
                let b = FULL_DECK[j];
                if a == aa[0] || a == aa[1] || b == aa[0] || b == aa[1] {
                    continue;
                }
                let is_kings = (a == kings[0] || a == kings[1]) && (b == kings[0] || b == kings[1]);
                if is_kings {
                    entries.push((a, b, 1.0));
                }
            }
        }
        let range = WeightedRange::new(entries);
        let mut rng = Rng::new(mix_seed(1, &["test"]));
        let result = equity_vs_ranges(aa, &[], &[range], 3000, &mut rng);
        assert!(
            result.equity > 0.78 && result.equity < 0.88,
            "equity={}",
            result.equity
        );
    }

    #[test]
    fn made_hand_equity_on_river_is_exact_against_single_hand() {
        let own = ids("As", "Ah");
        let board = [
            card_id(parse_card_code("Ad").unwrap()),
            card_id(parse_card_code("7c").unwrap()),
            card_id(parse_card_code("2d").unwrap()),
            card_id(parse_card_code("9h").unwrap()),
            card_id(parse_card_code("3s").unwrap()),
        ];
        let opp = ids("Ks", "Kh");
        let range = WeightedRange::new(vec![(opp[0], opp[1], 1.0)]);
        let mut rng = Rng::new(42);
        let result = equity_vs_ranges(own, &board, &[range], 200, &mut rng);
        assert!(
            (result.equity - 1.0).abs() < 1e-9,
            "equity={}",
            result.equity
        );
    }
}
