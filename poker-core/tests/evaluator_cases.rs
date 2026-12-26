mod common;

use common::c;
use poker_core::{
    best_holdem_hand, evaluate_five, Card, Category, EvalError, HandRank, PokerVariant, Rank, Suit,
    TexasHoldem,
};

fn rank(cards: [Card; 5]) -> HandRank {
    evaluate_five(cards).expect("valid five-card hand")
}

#[test]
fn evaluator_classifies_every_category_in_order() {
    let high = [
        c(Rank::Ace, Suit::Clubs),
        c(Rank::King, Suit::Diamonds),
        c(Rank::Nine, Suit::Hearts),
        c(Rank::Five, Suit::Spades),
        c(Rank::Two, Suit::Clubs),
    ];
    let pair = [
        c(Rank::Eight, Suit::Clubs),
        c(Rank::Eight, Suit::Diamonds),
        c(Rank::Ace, Suit::Hearts),
        c(Rank::King, Suit::Spades),
        c(Rank::Two, Suit::Clubs),
    ];
    let two_pair = [
        c(Rank::Jack, Suit::Clubs),
        c(Rank::Jack, Suit::Diamonds),
        c(Rank::Four, Suit::Hearts),
        c(Rank::Four, Suit::Spades),
        c(Rank::Ace, Suit::Clubs),
    ];
    let trips = [
        c(Rank::Queen, Suit::Clubs),
        c(Rank::Queen, Suit::Diamonds),
        c(Rank::Queen, Suit::Hearts),
        c(Rank::Ace, Suit::Spades),
        c(Rank::Two, Suit::Clubs),
    ];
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
    let flush = [
        c(Rank::Ace, Suit::Clubs),
        c(Rank::Jack, Suit::Clubs),
        c(Rank::Nine, Suit::Clubs),
        c(Rank::Five, Suit::Clubs),
        c(Rank::Two, Suit::Clubs),
    ];
    let full_house = [
        c(Rank::King, Suit::Clubs),
        c(Rank::King, Suit::Diamonds),
        c(Rank::King, Suit::Hearts),
        c(Rank::Two, Suit::Spades),
        c(Rank::Two, Suit::Hearts),
    ];
    let quads = [
        c(Rank::King, Suit::Clubs),
        c(Rank::King, Suit::Diamonds),
        c(Rank::King, Suit::Hearts),
        c(Rank::King, Suit::Spades),
        c(Rank::Two, Suit::Clubs),
    ];
    let straight_flush = [
        c(Rank::Ten, Suit::Hearts),
        c(Rank::Jack, Suit::Hearts),
        c(Rank::Queen, Suit::Hearts),
        c(Rank::King, Suit::Hearts),
        c(Rank::Ace, Suit::Hearts),
    ];

    let ordered = [
        (high, Category::HighCard),
        (pair, Category::OnePair),
        (two_pair, Category::TwoPair),
        (trips, Category::ThreeOfAKind),
        (wheel, Category::Straight),
        (straight, Category::Straight),
        (flush, Category::Flush),
        (full_house, Category::FullHouse),
        (quads, Category::FourOfAKind),
        (straight_flush, Category::StraightFlush),
    ];
    for (cards, category) in ordered {
        assert_eq!(rank(cards).category, category);
    }
    for window in ordered.windows(2) {
        assert!(
            rank(window[0].0) <= rank(window[1].0),
            "{:?} should not outrank {:?}",
            window[0].1,
            window[1].1
        );
    }
    for window in ordered[3..].windows(2) {
        assert!(rank(window[0].0) < rank(window[1].0));
    }
    assert_eq!(rank(wheel).kickers[0], 5);
    assert!(rank(straight) > rank(wheel));
}

#[test]
fn evaluator_compares_tiebreak_vectors_and_ignores_suits() {
    let high_a = [
        c(Rank::Ace, Suit::Clubs),
        c(Rank::King, Suit::Diamonds),
        c(Rank::Queen, Suit::Hearts),
        c(Rank::Jack, Suit::Spades),
        c(Rank::Nine, Suit::Clubs),
    ];
    let high_b = [
        c(Rank::Ace, Suit::Diamonds),
        c(Rank::King, Suit::Hearts),
        c(Rank::Queen, Suit::Spades),
        c(Rank::Jack, Suit::Clubs),
        c(Rank::Eight, Suit::Diamonds),
    ];
    assert!(rank(high_a) > rank(high_b));

    let pair_kicker = [
        c(Rank::Nine, Suit::Clubs),
        c(Rank::Nine, Suit::Diamonds),
        c(Rank::Ace, Suit::Hearts),
        c(Rank::King, Suit::Spades),
        c(Rank::Queen, Suit::Clubs),
    ];
    let pair_lower_kicker = [
        c(Rank::Nine, Suit::Hearts),
        c(Rank::Nine, Suit::Spades),
        c(Rank::Ace, Suit::Clubs),
        c(Rank::King, Suit::Diamonds),
        c(Rank::Jack, Suit::Hearts),
    ];
    assert!(rank(pair_kicker) > rank(pair_lower_kicker));

    let two_pair_high = [
        c(Rank::Ace, Suit::Clubs),
        c(Rank::Ace, Suit::Diamonds),
        c(Rank::King, Suit::Hearts),
        c(Rank::King, Suit::Spades),
        c(Rank::Two, Suit::Clubs),
    ];
    let two_pair_low = [
        c(Rank::Ace, Suit::Hearts),
        c(Rank::Ace, Suit::Spades),
        c(Rank::Queen, Suit::Clubs),
        c(Rank::Queen, Suit::Diamonds),
        c(Rank::King, Suit::Hearts),
    ];
    assert!(rank(two_pair_high) > rank(two_pair_low));

    let trips_a = [
        c(Rank::Queen, Suit::Clubs),
        c(Rank::Queen, Suit::Diamonds),
        c(Rank::Queen, Suit::Hearts),
        c(Rank::Ace, Suit::Spades),
        c(Rank::King, Suit::Clubs),
    ];
    let trips_k = [
        c(Rank::Queen, Suit::Spades),
        c(Rank::Queen, Suit::Hearts),
        c(Rank::Queen, Suit::Diamonds),
        c(Rank::Ace, Suit::Clubs),
        c(Rank::Jack, Suit::Spades),
    ];
    assert!(rank(trips_a) > rank(trips_k));

    let full_house_high = [
        c(Rank::King, Suit::Clubs),
        c(Rank::King, Suit::Diamonds),
        c(Rank::King, Suit::Hearts),
        c(Rank::Two, Suit::Spades),
        c(Rank::Two, Suit::Hearts),
    ];
    let full_house_low = [
        c(Rank::Queen, Suit::Clubs),
        c(Rank::Queen, Suit::Diamonds),
        c(Rank::Queen, Suit::Hearts),
        c(Rank::Ace, Suit::Spades),
        c(Rank::Ace, Suit::Hearts),
    ];
    assert!(rank(full_house_high) > rank(full_house_low));

    let quads_high = [
        c(Rank::King, Suit::Clubs),
        c(Rank::King, Suit::Diamonds),
        c(Rank::King, Suit::Hearts),
        c(Rank::King, Suit::Spades),
        c(Rank::Ace, Suit::Clubs),
    ];
    let quads_low = [
        c(Rank::Queen, Suit::Clubs),
        c(Rank::Queen, Suit::Diamonds),
        c(Rank::Queen, Suit::Hearts),
        c(Rank::Queen, Suit::Spades),
        c(Rank::Ace, Suit::Clubs),
    ];
    assert!(rank(quads_high) > rank(quads_low));

    let flush_a = [
        c(Rank::Ace, Suit::Clubs),
        c(Rank::King, Suit::Clubs),
        c(Rank::Nine, Suit::Clubs),
        c(Rank::Five, Suit::Clubs),
        c(Rank::Two, Suit::Clubs),
    ];
    let flush_b = [
        c(Rank::Ace, Suit::Hearts),
        c(Rank::King, Suit::Hearts),
        c(Rank::Nine, Suit::Hearts),
        c(Rank::Five, Suit::Hearts),
        c(Rank::Two, Suit::Hearts),
    ];
    let flush_c = [
        c(Rank::Ace, Suit::Spades),
        c(Rank::King, Suit::Spades),
        c(Rank::Nine, Suit::Spades),
        c(Rank::Four, Suit::Spades),
        c(Rank::Three, Suit::Spades),
    ];
    assert_eq!(rank(flush_a), rank(flush_b));
    assert!(rank(flush_a) > rank(flush_c));

    let straight_low = [
        c(Rank::Two, Suit::Clubs),
        c(Rank::Three, Suit::Diamonds),
        c(Rank::Four, Suit::Hearts),
        c(Rank::Five, Suit::Spades),
        c(Rank::Six, Suit::Clubs),
    ];
    let straight_high = [
        c(Rank::Three, Suit::Hearts),
        c(Rank::Four, Suit::Hearts),
        c(Rank::Five, Suit::Hearts),
        c(Rank::Six, Suit::Hearts),
        c(Rank::Seven, Suit::Hearts),
    ];
    assert!(rank(straight_high) > rank(straight_low));

    let duplicate = [
        c(Rank::Ace, Suit::Clubs),
        c(Rank::Ace, Suit::Clubs),
        c(Rank::King, Suit::Hearts),
        c(Rank::Queen, Suit::Spades),
        c(Rank::Jack, Suit::Clubs),
    ];
    assert_eq!(evaluate_five(duplicate), Err(EvalError::DuplicateCard));
}

#[test]
fn best_holdem_hand_uses_zero_one_or_two_hole_cards() {
    let hole_two = [c(Rank::Ten, Suit::Hearts), c(Rank::Jack, Suit::Hearts)];
    let board_for_two = [
        c(Rank::Queen, Suit::Hearts),
        c(Rank::King, Suit::Hearts),
        c(Rank::Ace, Suit::Hearts),
        c(Rank::Two, Suit::Clubs),
        c(Rank::Three, Suit::Diamonds),
    ];
    let best_two = best_holdem_hand(hole_two, &board_for_two).unwrap();
    assert_eq!(best_two.rank.category, Category::StraightFlush);
    assert!(best_two.cards.contains(&hole_two[0]));
    assert!(best_two.cards.contains(&hole_two[1]));

    let hole_one = [c(Rank::Ace, Suit::Spades), c(Rank::Two, Suit::Clubs)];
    let board_for_one = [
        c(Rank::King, Suit::Spades),
        c(Rank::Queen, Suit::Spades),
        c(Rank::Jack, Suit::Spades),
        c(Rank::Ten, Suit::Spades),
        c(Rank::Three, Suit::Hearts),
    ];
    let best_one = best_holdem_hand(hole_one, &board_for_one).unwrap();
    assert_eq!(best_one.rank.category, Category::StraightFlush);
    assert_eq!(best_one.rank.kickers[0], 14);
    assert!(best_one.cards.contains(&hole_one[0]));
    assert!(!best_one.cards.contains(&hole_one[1]));

    let hole_zero = [c(Rank::Two, Suit::Clubs), c(Rank::Three, Suit::Diamonds)];
    let board_for_zero = [
        c(Rank::Ten, Suit::Hearts),
        c(Rank::Jack, Suit::Hearts),
        c(Rank::Queen, Suit::Hearts),
        c(Rank::King, Suit::Hearts),
        c(Rank::Ace, Suit::Hearts),
    ];
    let best_zero = best_holdem_hand(hole_zero, &board_for_zero).unwrap();
    assert_eq!(best_zero.rank.category, Category::StraightFlush);
    assert!(best_zero
        .cards
        .iter()
        .all(|card| board_for_zero.contains(card)));
    assert!(best_zero.cards.iter().all(|card| !hole_zero.contains(card)));
}

#[test]
fn best_holdem_hand_selects_strongest_subset_and_validates_input() {
    let hole = [c(Rank::Ace, Suit::Spades), c(Rank::Ace, Suit::Hearts)];
    let board = [
        c(Rank::Ace, Suit::Diamonds),
        c(Rank::King, Suit::Clubs),
        c(Rank::King, Suit::Diamonds),
        c(Rank::Queen, Suit::Clubs),
        c(Rank::Jack, Suit::Clubs),
    ];
    let best = best_holdem_hand(hole, &board).unwrap();
    assert_eq!(best.rank.category, Category::FullHouse);
    assert_eq!(best.rank.kickers[..2], [14, 13]);

    let flush_hole = [c(Rank::Ace, Suit::Clubs), c(Rank::King, Suit::Clubs)];
    let flush_board = [
        c(Rank::Queen, Suit::Clubs),
        c(Rank::Jack, Suit::Clubs),
        c(Rank::Nine, Suit::Clubs),
        c(Rank::Two, Suit::Diamonds),
        c(Rank::Three, Suit::Hearts),
    ];
    let flush_best = best_holdem_hand(flush_hole, &flush_board).unwrap();
    assert_eq!(flush_best.rank.category, Category::Flush);
    assert_eq!(flush_best.rank.kickers, [14, 13, 12, 11, 9]);

    assert_eq!(
        best_holdem_hand(hole, &board_for_four_cards()),
        Err(EvalError::IncompleteBoard)
    );
    let duplicate_hole = [c(Rank::Ace, Suit::Spades), c(Rank::Ace, Suit::Spades)];
    assert_eq!(
        best_holdem_hand(duplicate_hole, &board),
        Err(EvalError::DuplicateCard)
    );
    let overlapping_hole = [c(Rank::Ace, Suit::Diamonds), c(Rank::Two, Suit::Clubs)];
    assert_eq!(
        best_holdem_hand(overlapping_hole, &board),
        Err(EvalError::DuplicateCard)
    );
    assert_eq!(
        TexasHoldem::evaluate(hole, &board),
        best_holdem_hand(hole, &board)
    );
}

fn board_for_four_cards() -> [Card; 4] {
    [
        c(Rank::Ace, Suit::Diamonds),
        c(Rank::King, Suit::Clubs),
        c(Rank::King, Suit::Diamonds),
        c(Rank::Queen, Suit::Clubs),
    ]
}
