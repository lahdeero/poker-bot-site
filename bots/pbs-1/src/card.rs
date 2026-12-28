//! Card encoding and a fast strategy-internal evaluator for Monte Carlo equity
//! and range weighting. The authoritative rules and hand evaluator remain in
//! `poker-core`; `hand_info` uses `poker-core` for live hand classification and
//! the tests verify this fast evaluator orders random hands identically.

use poker_core::{Card, Rank, Suit};

pub const RANKS: [Rank; 13] = [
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

pub const SUITS: [Suit; 4] = [Suit::Clubs, Suit::Diamonds, Suit::Hearts, Suit::Spades];

pub const FULL_DECK: [u8; 52] = {
    let mut deck = [0u8; 52];
    let mut i = 0;
    while i < 52 {
        deck[i] = i as u8;
        i += 1;
    }
    deck
};

#[inline]
pub fn rank_of(id: u8) -> u8 {
    id >> 2
}

#[inline]
pub fn suit_of(id: u8) -> u8 {
    id & 3
}

#[inline]
pub fn card_id(card: Card) -> u8 {
    let rank = (card.rank as u8).saturating_sub(2);
    let suit = card.suit as u8;
    rank * 4 + suit
}

#[inline]
pub fn card_from_id(id: u8) -> Card {
    Card::new(RANKS[(id >> 2) as usize], SUITS[(id & 3) as usize])
}

pub fn parse_card_code(code: &str) -> Result<Card, String> {
    let bytes = code.as_bytes();
    if bytes.len() != 2 {
        return Err(format!("invalid card code: {code:?}"));
    }
    let rank = match bytes[0] as char {
        '2' => Rank::Two,
        '3' => Rank::Three,
        '4' => Rank::Four,
        '5' => Rank::Five,
        '6' => Rank::Six,
        '7' => Rank::Seven,
        '8' => Rank::Eight,
        '9' => Rank::Nine,
        'T' => Rank::Ten,
        'J' => Rank::Jack,
        'Q' => Rank::Queen,
        'K' => Rank::King,
        'A' => Rank::Ace,
        other => return Err(format!("invalid card rank: {other:?}")),
    };
    let suit = match bytes[1] as char {
        'c' => Suit::Clubs,
        'd' => Suit::Diamonds,
        'h' => Suit::Hearts,
        's' => Suit::Spades,
        other => return Err(format!("invalid card suit: {other:?}")),
    };
    Ok(Card::new(rank, suit))
}

#[inline]
fn straight_high(mask: u32) -> Option<u8> {
    for high in (4..=12u8).rev() {
        let window = 0b1_1111u32 << (high - 4);
        if mask & window == window {
            return Some(high);
        }
    }
    let wheel = (1 << 12) | 0b1111;
    if mask & wheel == wheel {
        return Some(3);
    }
    None
}

/// Score a five-card hand. Higher is better; category in bits 20+ and kickers
/// packed in four-bit descending fields, matching `poker-core` ordering.
#[inline]
pub fn eval5(cards: [u8; 5]) -> u32 {
    let mut counts = [0u8; 13];
    let mut suit_counts = [0u8; 4];
    let mut suit_masks = [0u32; 4];
    let mut rank_mask = 0u32;
    for card in cards {
        let rank = rank_of(card);
        let suit = suit_of(card);
        counts[rank as usize] += 1;
        suit_counts[suit as usize] += 1;
        suit_masks[suit as usize] |= 1 << rank;
        rank_mask |= 1 << rank;
    }

    let flush_suit = (0..4).find(|&suit| suit_counts[suit] == 5);
    let straight = straight_high(rank_mask);

    let mut quad = None;
    let mut trip = None;
    let mut pairs = [None, None];
    let mut pair_count = 0usize;
    for rank in (0..13usize).rev() {
        match counts[rank] {
            4 => quad = Some(rank as u8),
            3 => trip = Some(rank as u8),
            2 => {
                if pair_count < 2 {
                    pairs[pair_count] = Some(rank as u8);
                    pair_count += 1;
                }
            }
            _ => {}
        }
    }

    let pack = |cat: u32, kickers: &[u8]| -> u32 {
        let mut score = cat << 20;
        for (index, kicker) in kickers.iter().take(5).enumerate() {
            score |= (*kicker as u32) << (16 - index * 4);
        }
        score
    };

    if let (Some(suit), Some(high)) = (flush_suit, straight) {
        let _ = suit;
        return pack(8, &[high]);
    }
    if let Some(rank) = quad {
        let kicker = (0..13usize)
            .rev()
            .find(|&r| r as u8 != rank && counts[r] == 1)
            .map(|r| r as u8)
            .unwrap_or(0);
        return pack(7, &[rank, kicker]);
    }
    if let (Some(trips), Some(pair)) = (trip, pairs[0]) {
        return pack(6, &[trips, pair]);
    }
    if let Some(suit) = flush_suit {
        let rank = suit_masks[suit];
        let mut kickers = Vec::with_capacity(5);
        for r in (0..13u8).rev() {
            if rank & (1 << r) != 0 {
                kickers.push(r);
            }
        }
        return pack(5, &kickers);
    }
    if let Some(high) = straight {
        return pack(4, &[high]);
    }
    if let Some(rank) = trip {
        let mut kickers = vec![rank];
        for r in (0..13u8).rev() {
            if r != rank && counts[r as usize] == 1 {
                kickers.push(r);
                if kickers.len() == 3 {
                    break;
                }
            }
        }
        return pack(3, &kickers);
    }
    if pair_count == 2 {
        let high_pair = pairs[0].unwrap();
        let low_pair = pairs[1].unwrap();
        let kicker = (0..13usize)
            .rev()
            .find(|&r| counts[r] == 1)
            .map(|r| r as u8)
            .unwrap_or(0);
        return pack(2, &[high_pair, low_pair, kicker]);
    }
    if let Some(pair) = pairs[0] {
        let mut kickers = vec![pair];
        for r in (0..13u8).rev() {
            if r != pair && counts[r as usize] == 1 {
                kickers.push(r);
                if kickers.len() == 4 {
                    break;
                }
            }
        }
        return pack(1, &kickers);
    }
    let mut kickers = Vec::with_capacity(5);
    for r in (0..13u8).rev() {
        if counts[r as usize] == 1 {
            kickers.push(r);
            if kickers.len() == 5 {
                break;
            }
        }
    }
    pack(0, &kickers)
}

/// Best five-card score from 5-7 cards.
pub fn eval_best(cards: &[u8]) -> u32 {
    let n = cards.len();
    if n < 5 {
        return 0;
    }
    if n == 5 {
        return eval5([cards[0], cards[1], cards[2], cards[3], cards[4]]);
    }
    let mut best = 0u32;
    for a in 0..n {
        for b in (a + 1)..n {
            for c in (b + 1)..n {
                for d in (c + 1)..n {
                    for e in (d + 1)..n {
                        let score = eval5([cards[a], cards[b], cards[c], cards[d], cards[e]]);
                        if score > best {
                            best = score;
                        }
                    }
                }
            }
        }
    }
    best
}

#[inline]
pub fn eval_holdem(hole: [u8; 2], board: &[u8]) -> u32 {
    let mut all = [0u8; 7];
    all[0] = hole[0];
    all[1] = hole[1];
    let mut len = 2;
    for card in board {
        all[len] = *card;
        len += 1;
    }
    eval_best(&all[..len])
}

pub fn category_of_score(score: u32) -> u8 {
    (score >> 20) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_and_royal_ordering() {
        let card = |rank: u8, suit: u8| rank * 4 + suit;
        let wheel = eval5([card(0, 0), card(1, 1), card(2, 2), card(3, 3), card(12, 0)]);
        let six_high = eval5([card(0, 0), card(1, 1), card(2, 2), card(3, 3), card(4, 0)]);
        let royal = eval5([
            card(8, 0),
            card(9, 1),
            card(10, 2),
            card(11, 3),
            card(12, 0),
        ]);
        assert_eq!(category_of_score(wheel), 4);
        assert_eq!(category_of_score(six_high), 4);
        assert!(six_high > wheel);
        assert_eq!(category_of_score(royal), 4);
        assert!(royal > six_high);
    }

    #[test]
    fn fast_evaluator_matches_poker_core_ordering() {
        use poker_core::best_holdem_hand;
        let mut rng = crate::rng::Rng::new(7);
        let mut deck = FULL_DECK.to_vec();
        for _ in 0..250 {
            rng.shuffle(&mut deck);
            let hole_a = [deck[0], deck[1]];
            let hole_b = [deck[2], deck[3]];
            let board_cards = [deck[4], deck[5], deck[6], deck[7], deck[8]];
            let board_rs: Vec<Card> = board_cards.iter().map(|id| card_from_id(*id)).collect();
            let pa = best_holdem_hand(
                [card_from_id(hole_a[0]), card_from_id(hole_a[1])],
                &board_rs,
            )
            .unwrap()
            .rank;
            let pb = best_holdem_hand(
                [card_from_id(hole_b[0]), card_from_id(hole_b[1])],
                &board_rs,
            )
            .unwrap()
            .rank;
            let fa = eval_holdem(hole_a, &board_cards);
            let fb = eval_holdem(hole_b, &board_cards);
            assert_eq!(pa.cmp(&pb), fa.cmp(&fb), "fast evaluator order mismatch");
        }
    }
}
