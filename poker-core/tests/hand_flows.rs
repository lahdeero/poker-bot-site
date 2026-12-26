mod common;

use common::{c, full_deck, heads_up, rigged_deck, stack_sum, three_handed};
use poker_core::{
    Action, Chips, Event, GameError, HandId, HandRank, PlayerId, PotAward, Rank, Street, Suit,
};

#[test]
fn heads_up_blind_order_and_street_progression() {
    let mut game = heads_up((100, 100));
    let events = game.start_hand(full_deck()).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        Event::HandStarted {
            hand_id: HandId(1),
            button: PlayerId(1),
        }
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        Event::BlindPosted {
            player: PlayerId(1),
            amount: Chips(1),
            big: false,
        }
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        Event::BlindPosted {
            player: PlayerId(2),
            amount: Chips(2),
            big: true,
        }
    )));
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));
    assert_eq!(game.public_view(None).unwrap().street, Street::Preflop);

    game.apply_action(PlayerId(1), Action::Call).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));
    let events = game.apply_action(PlayerId(2), Action::Check).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        Event::StreetAdvanced {
            street: Street::Flop
        }
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        Event::BoardDealt { cards } if cards.len() == 3
    )));
    assert_eq!(game.public_view(None).unwrap().street, Street::Flop);
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));

    game.apply_action(PlayerId(2), Action::Check).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));
    let events = game.apply_action(PlayerId(1), Action::Check).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        Event::StreetAdvanced {
            street: Street::Turn
        }
    )));
    assert_eq!(game.public_view(None).unwrap().board.len(), 4);
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));

    game.apply_action(PlayerId(2), Action::Check).unwrap();
    game.apply_action(PlayerId(1), Action::Check).unwrap();
    assert_eq!(game.public_view(None).unwrap().street, Street::River);
    assert_eq!(game.public_view(None).unwrap().board.len(), 5);
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));

    game.apply_action(PlayerId(2), Action::Check).unwrap();
    let events = game.apply_action(PlayerId(1), Action::Check).unwrap();
    assert!(events
        .iter()
        .any(|event| matches!(event, Event::HandCompleted { hand_id: HandId(1) })));
    assert!(game.last_result().is_some());
    assert_eq!(game.current_actor(), Err(GameError::HandNotRunning));
    assert_eq!(stack_sum(&game), 200);
    assert_eq!(
        game.last_result()
            .unwrap()
            .awards
            .iter()
            .map(|award| award.amount.0)
            .sum::<u64>(),
        4
    );
}

#[test]
fn three_handed_action_order_rotates_left_of_button_after_preflop() {
    let mut game = three_handed((100, 100, 100));
    game.start_hand(full_deck()).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));
    game.apply_action(PlayerId(1), Action::Call).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));
    game.apply_action(PlayerId(2), Action::Call).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));
    let events = game.apply_action(PlayerId(3), Action::Check).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        Event::StreetAdvanced {
            street: Street::Flop
        }
    )));
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));

    for expected in [PlayerId(2), PlayerId(3), PlayerId(1)] {
        assert_eq!(game.current_actor().unwrap(), Some(expected));
        game.apply_action(expected, Action::Check).unwrap();
    }
    assert_eq!(game.public_view(None).unwrap().street, Street::Turn);
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));

    for _ in 0..2 {
        for expected in [PlayerId(2), PlayerId(3), PlayerId(1)] {
            assert_eq!(game.current_actor().unwrap(), Some(expected));
            game.apply_action(expected, Action::Check).unwrap();
        }
    }
    assert!(game.last_result().is_some());
    assert_eq!(stack_sum(&game), 300);
    assert_eq!(
        game.last_result()
            .unwrap()
            .awards
            .iter()
            .map(|award| award.amount.0)
            .sum::<u64>(),
        6
    );
}

#[test]
fn big_blind_gets_option_to_raise_after_limps() {
    let mut game = three_handed((100, 100, 100));
    game.start_hand(full_deck()).unwrap();
    game.apply_action(PlayerId(1), Action::Call).unwrap();
    game.apply_action(PlayerId(2), Action::Call).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));

    let legal = game.legal_actions_for_current_player().unwrap();
    assert_eq!(legal.to_call, Chips(0));
    assert!(legal.can_check);
    assert_eq!(legal.min_raise_to, Some(Chips(4)));
    assert_eq!(legal.max_raise_to, Some(Chips(100)));

    let events = game
        .apply_action(PlayerId(3), Action::RaiseTo { total: Chips(4) })
        .unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        Event::ActionTaken {
            player: PlayerId(3),
            paid: Chips(2),
            ..
        }
    )));
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));
    game.apply_action(PlayerId(1), Action::Call).unwrap();
    game.apply_action(PlayerId(2), Action::Call).unwrap();
    assert_eq!(game.public_view(None).unwrap().street, Street::Flop);
    assert_eq!(game.public_view(None).unwrap().pot, Chips(12));
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));
}

#[test]
fn fold_win_ends_hand_without_board_or_showdown() {
    let mut game = heads_up((100, 100));
    game.start_hand(full_deck()).unwrap();
    let events = game.apply_action(PlayerId(1), Action::Fold).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        Event::PlayerFolded {
            player: PlayerId(1)
        }
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        Event::PotAwarded {
            amount: Chips(3),
            winners,
        } if winners == &vec![PlayerId(2)]
    )));
    assert!(!events
        .iter()
        .any(|event| matches!(event, Event::BoardDealt { .. })));

    let result = game.last_result().unwrap();
    assert_eq!(result.awards.len(), 1);
    assert_eq!(result.awards[0].amount, Chips(3));
    assert_eq!(result.awards[0].winners, vec![PlayerId(2)]);
    assert!(result.ranks.is_empty());
    assert_eq!(game.current_actor(), Err(GameError::HandNotRunning));
    assert_eq!(
        game.public_view(None).unwrap_err(),
        GameError::HandNotRunning
    );
    assert_eq!(
        game.players()
            .iter()
            .map(|p| (p.id, p.stack))
            .collect::<Vec<_>>(),
        vec![(PlayerId(1), Chips(99)), (PlayerId(2), Chips(101))]
    );
    assert_eq!(stack_sum(&game), 200);
}

#[test]
fn all_in_runout_resolves_side_pots() {
    let holes = vec![
        (
            PlayerId(1),
            [c(Rank::Ace, Suit::Spades), c(Rank::Ace, Suit::Hearts)],
        ),
        (
            PlayerId(2),
            [c(Rank::King, Suit::Diamonds), c(Rank::King, Suit::Hearts)],
        ),
        (
            PlayerId(3),
            [c(Rank::Queen, Suit::Diamonds), c(Rank::Queen, Suit::Hearts)],
        ),
    ];
    let board = vec![
        c(Rank::Two, Suit::Clubs),
        c(Rank::Seven, Suit::Diamonds),
        c(Rank::Nine, Suit::Hearts),
        c(Rank::Jack, Suit::Spades),
        c(Rank::Four, Suit::Clubs),
    ];
    let deck = rigged_deck(&[PlayerId(2), PlayerId(3), PlayerId(1)], &holes, &board);
    let mut game = three_handed((10, 20, 30));
    game.start_hand(deck).unwrap();
    game.apply_action(PlayerId(1), Action::AllIn).unwrap();
    game.apply_action(PlayerId(2), Action::AllIn).unwrap();
    let events = game.apply_action(PlayerId(3), Action::Call).unwrap();
    for street in [Street::Flop, Street::Turn, Street::River] {
        assert!(events.iter().any(|event| matches!(
            event,
            Event::StreetAdvanced { street: actual } if *actual == street
        )));
    }
    assert!(events.iter().any(|event| matches!(
        event,
        Event::BoardDealt { cards } if cards.len() == 5
    )));
    assert!(events
        .iter()
        .any(|event| matches!(event, Event::HandCompleted { hand_id: HandId(1) })));

    let result = game.last_result().unwrap();
    assert_eq!(result.ranks.len(), 3);
    assert_eq!(
        result
            .awards
            .iter()
            .map(|award| (award.amount, award.winners.clone()))
            .collect::<Vec<_>>(),
        vec![
            (Chips(30), vec![PlayerId(1)]),
            (Chips(20), vec![PlayerId(2)]),
        ]
    );
    assert_eq!(
        game.players()
            .iter()
            .map(|p| (p.id, p.stack))
            .collect::<Vec<_>>(),
        vec![
            (PlayerId(1), Chips(30)),
            (PlayerId(2), Chips(20)),
            (PlayerId(3), Chips(10)),
        ]
    );
    assert_eq!(stack_sum(&game), 60);
}

#[test]
fn all_in_blinds_run_out_automatically_on_start() {
    let holes = vec![
        (
            PlayerId(1),
            [c(Rank::Ace, Suit::Spades), c(Rank::Ace, Suit::Hearts)],
        ),
        (
            PlayerId(2),
            [c(Rank::King, Suit::Diamonds), c(Rank::King, Suit::Hearts)],
        ),
    ];
    let board = vec![
        c(Rank::Two, Suit::Clubs),
        c(Rank::Seven, Suit::Diamonds),
        c(Rank::Nine, Suit::Hearts),
        c(Rank::Jack, Suit::Spades),
        c(Rank::Four, Suit::Clubs),
    ];
    let deck = rigged_deck(&[PlayerId(1), PlayerId(2)], &holes, &board);
    let mut game = heads_up((1, 2));
    let events = game.start_hand(deck).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        Event::BoardDealt { cards } if cards.len() == 5
    )));
    assert!(events
        .iter()
        .any(|event| matches!(event, Event::HandCompleted { hand_id: HandId(1) })));
    assert_eq!(game.current_actor(), Err(GameError::HandNotRunning));
    let result = game.last_result().unwrap();
    assert_eq!(
        result
            .awards
            .iter()
            .map(|award| (award.amount, award.winners.clone()))
            .collect::<Vec<_>>(),
        vec![(Chips(2), vec![PlayerId(1)]), (Chips(1), vec![PlayerId(2)]),]
    );
    assert_eq!(
        game.players()
            .iter()
            .map(|p| (p.id, p.stack))
            .collect::<Vec<_>>(),
        vec![(PlayerId(1), Chips(2)), (PlayerId(2), Chips(1))]
    );
    assert_eq!(stack_sum(&game), 3);
}

#[test]
fn consecutive_hands_rotate_button_and_increment_hand_id() {
    let mut game = heads_up((100, 100));
    game.start_hand(full_deck()).unwrap();
    game.apply_action(PlayerId(1), Action::Call).unwrap();
    game.apply_action(PlayerId(2), Action::Check).unwrap();
    for _ in 0..3 {
        game.apply_action(PlayerId(2), Action::Check).unwrap();
        game.apply_action(PlayerId(1), Action::Check).unwrap();
    }
    assert_eq!(game.last_result().unwrap().hand_id, HandId(1));
    assert_eq!(stack_sum(&game), 200);

    let events = game.start_hand(full_deck()).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        Event::HandStarted {
            hand_id: HandId(2),
            button: PlayerId(2),
        }
    )));
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));
    game.apply_action(PlayerId(2), Action::Fold).unwrap();
    let result = game.last_result().unwrap();
    assert_eq!(result.hand_id, HandId(2));
    assert_eq!(result.awards[0].winners, vec![PlayerId(1)]);
    assert_eq!(stack_sum(&game), 200);
}

#[test]
fn zero_stack_players_are_not_dealt_or_asked_to_act() {
    let mut game = three_handed((100, 0, 100));
    let events = game.start_hand(full_deck()).unwrap();
    let dealt = events
        .iter()
        .filter_map(|event| match event {
            Event::CardsDealt { player } => Some(*player),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(dealt, vec![PlayerId(1), PlayerId(3)]);
    assert_eq!(game.hole_cards_for(PlayerId(2)).unwrap(), None);
    let view = game.public_view(None).unwrap();
    let absent = view
        .players
        .iter()
        .find(|player| player.id == PlayerId(2))
        .unwrap();
    assert!(absent.folded);
    assert!(absent.all_in);
    assert_eq!(absent.stack, Chips(0));
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));

    game.apply_action(PlayerId(1), Action::Call).unwrap();
    game.apply_action(PlayerId(3), Action::Check).unwrap();
    assert_eq!(game.public_view(None).unwrap().street, Street::Flop);
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));
    for _ in 0..3 {
        game.apply_action(PlayerId(3), Action::Check).unwrap();
        game.apply_action(PlayerId(1), Action::Check).unwrap();
    }
    assert!(game.last_result().is_some());
    assert_eq!(stack_sum(&game), 200);
}

#[test]
fn hole_card_privacy_and_authoritative_accessor() {
    let mut game = three_handed((100, 100, 100));
    game.start_hand(full_deck()).unwrap();
    let public = game.public_view(None).unwrap();
    assert!(public
        .players
        .iter()
        .all(|player| player.hole_cards.is_none()));

    let private = game.public_view(Some(PlayerId(2))).unwrap();
    for player in &private.players {
        if player.id == PlayerId(2) {
            assert!(player.hole_cards.is_some());
        } else {
            assert!(player.hole_cards.is_none());
        }
    }
    for id in [PlayerId(1), PlayerId(2), PlayerId(3)] {
        assert!(game.hole_cards_for(id).unwrap().is_some());
    }
    assert_eq!(
        game.hole_cards_for(PlayerId(2)).unwrap(),
        private
            .players
            .iter()
            .find(|player| player.id == PlayerId(2))
            .unwrap()
            .hole_cards
    );

    while let Ok(Some(actor)) = game.current_actor() {
        let legal = game.legal_actions_for_current_player().unwrap();
        let action = if legal.can_check {
            Action::Check
        } else {
            Action::Call
        };
        game.apply_action(actor, action).unwrap();
    }
    assert!(game.last_result().is_some());
    assert_eq!(
        game.hole_cards_for(PlayerId(1)).unwrap_err(),
        GameError::HandNotRunning
    );
    assert_eq!(
        game.public_view(None).unwrap_err(),
        GameError::HandNotRunning
    );
}

#[test]
fn deterministic_replay_produces_identical_results() {
    type ReplayState = (
        Vec<(PlayerId, Chips)>,
        HandId,
        Vec<PotAward>,
        Vec<(PlayerId, HandRank)>,
    );

    fn replay() -> ReplayState {
        let holes = vec![
            (
                PlayerId(1),
                [c(Rank::Ace, Suit::Spades), c(Rank::Ace, Suit::Hearts)],
            ),
            (
                PlayerId(2),
                [c(Rank::King, Suit::Diamonds), c(Rank::King, Suit::Hearts)],
            ),
            (
                PlayerId(3),
                [c(Rank::Queen, Suit::Diamonds), c(Rank::Queen, Suit::Hearts)],
            ),
        ];
        let board = vec![
            c(Rank::Two, Suit::Clubs),
            c(Rank::Seven, Suit::Diamonds),
            c(Rank::Nine, Suit::Hearts),
            c(Rank::Jack, Suit::Spades),
            c(Rank::Four, Suit::Clubs),
        ];
        let deck = rigged_deck(&[PlayerId(2), PlayerId(3), PlayerId(1)], &holes, &board);
        let mut game = three_handed((10, 20, 50));
        game.start_hand(deck).unwrap();
        game.apply_action(PlayerId(1), Action::AllIn).unwrap();
        game.apply_action(PlayerId(2), Action::AllIn).unwrap();
        game.apply_action(PlayerId(3), Action::Call).unwrap();
        let result = game.last_result().unwrap();
        let mut ranks = result
            .ranks
            .iter()
            .map(|(player, rank)| (*player, *rank))
            .collect::<Vec<_>>();
        ranks.sort_by_key(|(player, _)| *player);
        (
            game.players()
                .iter()
                .map(|player| (player.id, player.stack))
                .collect(),
            result.hand_id,
            result.awards.clone(),
            ranks,
        )
    }

    assert_eq!(replay(), replay());
}

#[test]
fn players_can_be_changed_only_between_hands() {
    let mut game = three_handed((100, 100, 100));
    game.start_hand(full_deck()).unwrap();
    game.apply_action(PlayerId(1), Action::Fold).unwrap();
    game.apply_action(PlayerId(2), Action::Fold).unwrap();
    assert!(game.last_result().is_some());

    let removed = game.remove_player(PlayerId(2)).unwrap();
    assert_eq!(removed.id, PlayerId(2));
    game.add_player(poker_core::Player {
        id: PlayerId(4),
        seat: 2,
        stack: Chips(150),
    })
    .unwrap();
    let events = game.start_hand(full_deck()).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        Event::HandStarted {
            hand_id: HandId(2),
            ..
        }
    )));
    assert_eq!(
        game.players()
            .iter()
            .map(|player| (player.id, player.seat, player.stack))
            .collect::<Vec<_>>(),
        vec![
            (PlayerId(1), 1, Chips(98)),
            (PlayerId(4), 2, Chips(150)),
            (PlayerId(3), 3, Chips(100)),
        ]
    );
}
