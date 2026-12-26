//! Postflop hand, draw, and board-texture evaluation built on `poker-core`'s
//! five-card evaluator.

use poker_core::{evaluate_five, Card, Category, EvalError, HandRank, Rank, Street};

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
    Ok(PostflopInfo {
        category: best_rank.category,
        best_rank,
        tier,
        overpair,
        top_pair,
        own_pair,
        draws,
        texture,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cards(codes: &[&str]) -> Vec<Card> {
        codes
            .iter()
            .map(|code| crate::observation::parse_card(code).unwrap())
            .collect()
    }

    fn hole(codes: &[&str]) -> [Card; 2] {
        let parsed = cards(codes);
        [parsed[0], parsed[1]]
    }

    #[test]
    fn classifies_set_top_pair_and_overpair() {
        let board = cards(&["As", "7d", "2c"]);
        let set = analyze(hole(&["Ah", "Ac"]), &board, Street::Flop).unwrap();
        assert_eq!(set.tier, MadeTier::Monster);
        let top = analyze(hole(&["Ah", "Qc"]), &board, Street::Flop).unwrap();
        assert_eq!(top.tier, MadeTier::Good);
        assert!(top.top_pair);
        let over_board = cards(&["Qs", "7d", "2c"]);
        let over = analyze(hole(&["Kh", "Kc"]), &over_board, Street::Flop).unwrap();
        assert_eq!(over.tier, MadeTier::Good);
        assert!(over.overpair);
        let weak = analyze(
            hole(&["Qh", "Jc"]),
            &cards(&["9s", "7d", "2c"]),
            Street::Flop,
        )
        .unwrap();
        assert_eq!(weak.tier, MadeTier::Weak);
    }

    #[test]
    fn detects_flush_and_straight_draws() {
        let board = cards(&["As", "8s", "4c"]);
        let flush = analyze(hole(&["Ks", "Js"]), &board, Street::Flop).unwrap();
        assert!(flush.draws.flush_draw);
        let straight = analyze(
            hole(&["6h", "5d"]),
            &cards(&["8c", "7d", "2s"]),
            Street::Flop,
        )
        .unwrap();
        assert!(straight.draws.open_ended);
        assert!(!straight.draws.flush_draw);
        let gutshot = analyze(
            hole(&["9h", "5d"]),
            &cards(&["8c", "7d", "2s"]),
            Street::Flop,
        )
        .unwrap();
        assert!(gutshot.draws.straight_draw);
        assert!(!gutshot.draws.open_ended);
    }

    #[test]
    fn classifies_wet_and_dry_textures() {
        let dry = analyze_texture(&cards(&["Ks", "7d", "2c"]));
        assert!(!dry.wet);
        let wet = analyze_texture(&cards(&["9s", "8s", "4c"]));
        assert!(wet.wet);
        assert!(wet.two_suit);
        assert!(wet.connected);
        let paired = analyze_texture(&cards(&["As", "Ad", "7c"]));
        assert!(paired.paired);
    }
}
