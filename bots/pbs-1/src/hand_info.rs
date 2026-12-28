//! Live postflop hand classification, draw/texture detection, and a quick
//! strength metric for Bayesian range weighting. Authoritative made-hand
//! classification uses `poker-core`'s evaluator over five-card subsets.

use poker_core::{evaluate_five, Card, Category, EvalError, HandRank, Rank, Street};

use crate::card::{category_of_score, eval_best, rank_of, suit_of};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MadeTier {
    Monster,
    Strong,
    Good,
    Marginal,
    Weak,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawInfo {
    pub flush_draw: bool,
    pub straight_draw: bool,
    pub open_ended: bool,
    pub straight_out_ranks: u8,
    pub combo_draw: bool,
}

impl DrawInfo {
    pub fn any(self) -> bool {
        self.flush_draw || self.straight_draw
    }

    pub fn strong(self) -> bool {
        self.combo_draw || self.flush_draw || self.open_ended
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BoardTexture {
    pub paired: bool,
    pub two_suit: bool,
    pub three_suit: bool,
    pub four_suit: bool,
    pub connected: bool,
    pub straight_dense: bool,
    pub wet: bool,
    pub dangerous_for_one_pair: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct PostflopInfo {
    pub category: Category,
    pub best_rank: HandRank,
    pub tier: MadeTier,
    pub overpair: bool,
    pub top_pair: bool,
    pub own_pair: bool,
    pub draws: DrawInfo,
    pub texture: BoardTexture,
    pub made_strength: f64,
}

fn rank_value(rank: Rank) -> u8 {
    rank as u8
}

fn straight_windows() -> [[u8; 5]; 10] {
    [
        [14, 2, 3, 4, 5],
        [2, 3, 4, 5, 6],
        [3, 4, 5, 6, 7],
        [4, 5, 6, 7, 8],
        [5, 6, 7, 8, 9],
        [6, 7, 8, 9, 10],
        [7, 8, 9, 10, 11],
        [8, 9, 10, 11, 12],
        [9, 10, 11, 12, 13],
        [10, 11, 12, 13, 14],
    ]
}

pub fn best_rank(hole: [Card; 2], board: &[Card]) -> Result<HandRank, EvalError> {
    if board.len() < 3 || board.len() > 5 {
        return Err(EvalError::IncompleteBoard);
    }
    let mut cards = Vec::with_capacity(2 + board.len());
    cards.push(hole[0]);
    cards.push(hole[1]);
    cards.extend_from_slice(board);
    let n = cards.len();
    let mut best: Option<HandRank> = None;
    for a in 0..n {
        for b in (a + 1)..n {
            for c in (b + 1)..n {
                for d in (c + 1)..n {
                    for e in (d + 1)..n {
                        let rank =
                            evaluate_five([cards[a], cards[b], cards[c], cards[d], cards[e]])?;
                        if best.is_none_or(|old| rank > old) {
                            best = Some(rank);
                        }
                    }
                }
            }
        }
    }
    best.ok_or(EvalError::IncompleteBoard)
}

fn classify_made(hole: [Card; 2], board: &[Card], rank: HandRank) -> (MadeTier, bool, bool, bool) {
    let hole_pair = hole[0].rank == hole[1].rank;
    let hole_ranks = [rank_value(hole[0].rank), rank_value(hole[1].rank)];
    let board_ranks: Vec<u8> = board.iter().map(|c| rank_value(c.rank)).collect();
    let board_max = board_ranks.iter().copied().max().unwrap_or(0);
    match rank.category {
        Category::FullHouse
        | Category::FourOfAKind
        | Category::StraightFlush
        | Category::Flush
        | Category::Straight
        | Category::ThreeOfAKind => (MadeTier::Monster, false, false, true),
        Category::TwoPair => (MadeTier::Strong, false, false, true),
        Category::OnePair => {
            let pair_rank = rank.kickers[0];
            let own_pair = hole_pair || hole_ranks.contains(&pair_rank);
            if !own_pair {
                return (MadeTier::Marginal, false, false, false);
            }
            if hole_pair {
                if pair_rank > board_max {
                    return (MadeTier::Good, true, false, true);
                }
                return (MadeTier::Marginal, false, false, true);
            }
            if pair_rank >= board_max && hole_ranks.contains(&pair_rank) {
                (MadeTier::Good, false, true, true)
            } else {
                (MadeTier::Marginal, false, false, true)
            }
        }
        Category::HighCard => {
            let hole_high = hole_ranks.iter().copied().max().unwrap_or(0);
            if hole_high >= 13 && hole_high >= board_max {
                (MadeTier::Marginal, false, false, false)
            } else {
                (MadeTier::Weak, false, false, false)
            }
        }
    }
}

pub fn analyze_texture(board: &[Card]) -> BoardTexture {
    let mut suit_counts = [0u8; 4];
    for card in board {
        suit_counts[card.suit as usize] += 1;
    }
    let max_suit = suit_counts.iter().copied().max().unwrap_or(0);
    let mut rank_counts = [0u8; 15];
    let mut distinct = Vec::new();
    for card in board {
        let value = rank_value(card.rank);
        if rank_counts[value as usize] == 0 {
            distinct.push(value);
        }
        rank_counts[value as usize] += 1;
    }
    distinct.sort_unstable();
    let paired = rank_counts.iter().any(|count| *count >= 2);
    let connected = distinct.iter().enumerate().any(|(i, rank)| {
        distinct[i + 1..]
            .iter()
            .any(|other| other.abs_diff(*rank) <= 2)
    }) || (rank_counts[14] > 0 && rank_counts[2] > 0);
    let mut straight_density = 0u8;
    for window in straight_windows() {
        let present = window
            .iter()
            .filter(|rank| rank_counts[**rank as usize] > 0)
            .count() as u8;
        straight_density = straight_density.max(present);
    }
    let two_suit = max_suit >= 2;
    let three_suit = max_suit >= 3;
    let four_suit = max_suit >= 4;
    let straight_dense = if board.len() >= 4 {
        straight_density >= 4
    } else {
        straight_density >= 3
    };
    let wet = two_suit || connected || straight_dense || three_suit;
    let dangerous_for_one_pair =
        three_suit || straight_dense || (board.len() >= 4 && (paired || connected));
    BoardTexture {
        paired,
        two_suit,
        three_suit,
        four_suit,
        connected,
        straight_dense,
        wet,
        dangerous_for_one_pair,
    }
}

pub fn analyze_draws(hole: [Card; 2], board: &[Card], category: Category) -> DrawInfo {
    if board.len() >= 5 || category >= Category::Straight {
        return DrawInfo::default();
    }
    let mut all = Vec::with_capacity(2 + board.len());
    all.push(hole[0]);
    all.push(hole[1]);
    all.extend_from_slice(board);
    let mut suit_counts = [0u8; 4];
    let mut hole_suit_counts = [0u8; 4];
    for card in all.iter() {
        suit_counts[card.suit as usize] += 1;
    }
    for card in hole.iter() {
        hole_suit_counts[card.suit as usize] += 1;
    }
    let flush_draw = (0..4).any(|suit| suit_counts[suit] == 4 && hole_suit_counts[suit] >= 1);

    let mut present = [false; 15];
    for card in all.iter() {
        present[rank_value(card.rank) as usize] = true;
    }
    let hole_values = [rank_value(hole[0].rank), rank_value(hole[1].rank)];
    let mut out_ranks = [false; 15];
    for window in straight_windows() {
        let missing: Vec<u8> = window
            .iter()
            .copied()
            .filter(|r| !present[*r as usize])
            .collect();
        if missing.len() != 1 {
            continue;
        }
        if !window.iter().any(|rank| hole_values.contains(rank)) {
            continue;
        }
        out_ranks[missing[0] as usize] = true;
    }
    let straight_out_ranks = out_ranks.iter().filter(|present| **present).count() as u8;
    let straight_draw = straight_out_ranks > 0;
    let open_ended = straight_out_ranks >= 2;
    DrawInfo {
        flush_draw,
        straight_draw,
        open_ended,
        straight_out_ranks,
        combo_draw: flush_draw && straight_draw,
    }
}

pub fn analyze(hole: [Card; 2], board: &[Card], _street: Street) -> Result<PostflopInfo, String> {
    let best_rank =
        best_rank(hole, board).map_err(|error| format!("could not evaluate hand: {error:?}"))?;
    let (tier, overpair, top_pair, own_pair) = classify_made(hole, board, best_rank);
    let texture = analyze_texture(board);
    let draws = analyze_draws(hole, board, best_rank.category);
    let made_strength = made_strength_score(best_rank, tier);
    Ok(PostflopInfo {
        category: best_rank.category,
        best_rank,
        tier,
        overpair,
        top_pair,
        own_pair,
        draws,
        texture,
        made_strength,
    })
}

fn made_strength_score(rank: HandRank, tier: MadeTier) -> f64 {
    let base = match rank.category {
        Category::HighCard => {
            let high = rank.kickers[0];
            if high >= 13 {
                0.18
            } else if high >= 11 {
                0.14
            } else {
                0.10
            }
        }
        Category::OnePair => {
            let pair_rank = rank.kickers[0];
            let kicker = rank.kickers[1];
            let base = match tier {
                MadeTier::Good => 0.50,
                MadeTier::Marginal => 0.36,
                _ => 0.30,
            };
            base + (pair_rank as f64 - 2.0) * 0.012 + (kicker as f64 - 2.0) * 0.004
        }
        Category::TwoPair => 0.72,
        Category::ThreeOfAKind => 0.82,
        Category::Straight => 0.88,
        Category::Flush => 0.93,
        Category::FullHouse => 0.965,
        Category::FourOfAKind => 0.99,
        Category::StraightFlush => 0.998,
    };
    base.clamp(0.0, 1.0)
}

/// Fast 0..1 hand strength for an opponent combo on a public board, including
/// approximate draw equity. Used only for range likelihood weighting.
pub fn quick_strength(hole: [u8; 2], board: &[u8]) -> f64 {
    let mut cards = [0u8; 7];
    cards[0] = hole[0];
    cards[1] = hole[1];
    let board_len = board.len().min(5);
    for (index, card) in board.iter().take(5).enumerate() {
        cards[2 + index] = *card;
    }
    let len = 2 + board_len;
    if len < 5 {
        return quick_preflop_strength(hole);
    }
    let score = eval_best(&cards[..len]);
    let category = category_of_score(score);
    let base_by_category: [f64; 9] = [0.08, 0.36, 0.64, 0.80, 0.89, 0.94, 0.975, 0.993, 0.999];
    let base = base_by_category[category.min(8) as usize];
    // Decode packed kickers into a 0..1 within-category fraction so paired
    // boards and kicker differences are ordered rather than collapsed.
    let mut kicker_digits = 0.0f64;
    for index in 0..5 {
        let nibble = ((score >> (16 - index * 4)) & 0xF) as f64;
        kicker_digits = kicker_digits * 13.0 + nibble;
    }
    let kicker_fraction = kicker_digits / 13.0f64.powi(5);
    let next_base = if (category as usize) + 1 < base_by_category.len() {
        base_by_category[category as usize + 1]
    } else {
        1.0
    };
    let mut strength: f64 = base + kicker_fraction * (next_base - base) * 0.90;

    if board_len < 5 && category < 4 {
        // Draw bonuses using the same public rank/suit structure.
        let mut suit_counts = [0u8; 4];
        let mut rank_mask = 0u16;
        let hole_suit = suit_of(hole[0]);
        let mut hole_suited = hole_suit == suit_of(hole[1]);
        for card in hole.iter() {
            suit_counts[suit_of(*card) as usize] += 1;
            rank_mask |= 1 << rank_of(*card);
        }
        for card in board.iter() {
            suit_counts[suit_of(*card) as usize] += 1;
            rank_mask |= 1 << rank_of(*card);
        }
        let flush_draw = (0..4).any(|suit| suit_counts[suit] == 4) && hole_suited;
        hole_suited = hole_suited && flush_draw;
        let _ = hole_suited;
        let mut straight_out_ranks = 0u8;
        let windows: [u16; 10] = [
            0b1_0000_0000_1111,
            0b1_1111,
            0b11_1110,
            0b111_1100,
            0b1111_1000,
            0b1_1111_0000,
            0b11_1110_0000,
            0b111_1100_0000,
            0b1111_1000_0000,
            0b1_1111_0000_0000,
        ];
        for window in windows {
            let missing = window & !rank_mask;
            if missing.count_ones() == 1 && window & (1 << rank_of(hole[0])) != 0
                || missing.count_ones() == 1 && window & (1 << rank_of(hole[1])) != 0
            {
                straight_out_ranks += 1;
            }
        }
        if flush_draw {
            strength += 0.14;
        }
        if straight_out_ranks >= 2 {
            strength += 0.11;
        } else if straight_out_ranks == 1 {
            strength += 0.045;
        }
        if flush_draw && straight_out_ranks > 0 {
            strength += 0.05;
        }
    }
    strength.clamp(0.0, 1.0)
}

fn quick_preflop_strength(hole: [u8; 2]) -> f64 {
    let class = crate::ranges::HandClass::from_cards(hole);
    let top = crate::ranges::top_fraction(class);
    (1.0 - top).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::parse_card_code;

    fn cards(codes: &[&str]) -> Vec<Card> {
        codes
            .iter()
            .map(|code| parse_card_code(code).unwrap())
            .collect()
    }

    fn hole(codes: &[&str]) -> [Card; 2] {
        let parsed = cards(codes);
        [parsed[0], parsed[1]]
    }

    #[test]
    fn classifies_made_hands_and_draws() {
        let board = cards(&["As", "7d", "2c"]);
        let set = analyze(hole(&["Ah", "Ac"]), &board, Street::Flop).unwrap();
        assert_eq!(set.tier, MadeTier::Monster);
        let top = analyze(hole(&["Ah", "Qc"]), &board, Street::Flop).unwrap();
        assert_eq!(top.tier, MadeTier::Good);
        assert!(top.top_pair);
        let flush = analyze(
            hole(&["Ks", "Js"]),
            &cards(&["As", "8s", "4c"]),
            Street::Flop,
        )
        .unwrap();
        assert!(flush.draws.flush_draw);
    }

    #[test]
    fn quick_strength_is_bounded_and_ordered() {
        let d = |code: &str| crate::card::card_id(parse_card_code(code).unwrap());
        let board = [d("As"), d("Kd"), d("7c"), d("2h"), d("2s")];
        let set = quick_strength([d("Ah"), d("Ac")], &board);
        let top = quick_strength([d("Ah"), d("Qc")], &board);
        let air = quick_strength([d("Qh"), d("Jc")], &board);
        assert!(set > top);
        assert!(top > air);
        assert!((0.0..=1.0).contains(&set));
    }
}
