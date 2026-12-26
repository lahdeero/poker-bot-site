mod common;

use common::{
    c, full_deck, game_with_stacks, heads_up, rigged_deck, stack_sum, standard_rules, three_handed,
};
use poker_core::{
    Action, Card, Category, Chips, Game, GameError, HoldemRules, Player, PlayerId, Rank, Street,
    Suit,
};

fn debug_state(game: &Game) -> String {
    format!("{game:?}")
}

#[test]
fn game_and_player_setup_validates_inputs() {
    assert_eq!(
        Game::new(HoldemRules {
            small_blind: Chips(0),
            big_blind: Chips(2),
        })
        .unwrap_err(),
        GameError::InvalidConfig
    );
    assert_eq!(
        Game::new(HoldemRules {
            small_blind: Chips(2),
            big_blind: Chips(1),
        })
        .unwrap_err(),
        GameError::InvalidConfig
    );

    let mut game = game_with_stacks(&[100, 100]);
    assert_eq!(
        game.add_player(Player {
            id: PlayerId(1),
            seat: 3,
            stack: Chips(10),
        }),
        Err(GameError::DuplicatePlayer)
    );
    assert_eq!(
        game.add_player(Player {
            id: PlayerId(3),
            seat: 1,
            stack: Chips(10),
        }),
        Err(GameError::DuplicateSeat)
    );
    assert_eq!(
        game.add_player(Player {
            id: PlayerId(3),
            seat: 3,
            stack: Chips(u64::MAX),
        }),
        Err(GameError::AmountOverflow)
    );
    assert_eq!(
        game.remove_player(PlayerId(99)),
        Err(GameError::PlayerNotFound)
    );

    let mut empty = Game::new(standard_rules()).unwrap();
    assert_eq!(
        empty.start_hand(full_deck()),
        Err(GameError::NotEnoughPlayers)
    );
    let mut short_game = heads_up((100, 100));
    let mut short_deck = full_deck();
    short_deck.pop();
    assert_eq!(
        short_game.start_hand(short_deck),
        Err(GameError::InvalidDeck)
    );
    let mut duplicate_deck = full_deck();
    duplicate_deck[1] = duplicate_deck[0];
    assert_eq!(
        short_game.start_hand(duplicate_deck),
        Err(GameError::InvalidDeck)
    );

    let mut active = heads_up((100, 100));
    active.start_hand(full_deck()).unwrap();
    assert_eq!(
        active.start_hand(full_deck()),
        Err(GameError::HandAlreadyRunning)
    );
    assert_eq!(
        active.add_player(Player {
            id: PlayerId(3),
            seat: 3,
            stack: Chips(100),
        }),
        Err(GameError::HandAlreadyRunning)
    );
    assert_eq!(
        active.remove_player(PlayerId(1)),
        Err(GameError::HandAlreadyRunning)
    );
}

#[test]
fn invalid_actions_are_rejected_atomically() {
    let mut game = three_handed((100, 100, 100));
    game.start_hand(full_deck()).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));
    let before = debug_state(&game);

    assert_eq!(
        game.apply_action(PlayerId(2), Action::Call),
        Err(GameError::WrongActor)
    );
    assert_eq!(
        game.apply_action(PlayerId(1), Action::Check),
        Err(GameError::IllegalAction)
    );
    assert_eq!(
        game.apply_action(PlayerId(1), Action::Bet { total: Chips(6) }),
        Err(GameError::IllegalAction)
    );
    assert_eq!(
        game.apply_action(PlayerId(1), Action::RaiseTo { total: Chips(3) }),
        Err(GameError::IllegalAction)
    );
    assert_eq!(
        game.apply_action(PlayerId(1), Action::RaiseTo { total: Chips(101) }),
        Err(GameError::IllegalAction)
    );
    assert_eq!(debug_state(&game), before);
}

#[test]
fn legal_actions_track_raise_bounds_and_street_reset() {
    let mut game = three_handed((100, 100, 100));
    game.start_hand(full_deck()).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));
    let legal = game.legal_actions_for_current_player().unwrap();
    assert_eq!(legal.to_call, Chips(2));
    assert!(legal.can_fold);
    assert!(!legal.can_check);
    assert!(legal.can_call);
    assert_eq!(legal.min_raise_to, Some(Chips(4)));
    assert_eq!(legal.max_raise_to, Some(Chips(100)));

    let events = game
        .apply_action(PlayerId(1), Action::RaiseTo { total: Chips(6) })
        .unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        poker_core::Event::ActionTaken {
            player: PlayerId(1),
            paid: Chips(6),
            ..
        }
    )));
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));
    let legal = game.legal_actions_for_current_player().unwrap();
    assert_eq!(legal.to_call, Chips(5));
    assert_eq!(legal.min_raise_to, Some(Chips(10)));
    assert_eq!(legal.max_raise_to, Some(Chips(100)));

    game.apply_action(PlayerId(2), Action::Call).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));
    game.apply_action(PlayerId(3), Action::Call).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));
    let view = game.public_view(None).unwrap();
    assert_eq!(view.street, Street::Flop);
    assert_eq!(view.board.len(), 3);
    assert_eq!(view.pot, Chips(18));

    let legal = game.legal_actions_for_current_player().unwrap();
    assert_eq!(legal.to_call, Chips(0));
    assert!(legal.can_check);
    assert!(!legal.can_call);
    assert_eq!(legal.min_raise_to, Some(Chips(2)));
    assert_eq!(legal.max_raise_to, Some(Chips(94)));

    assert_eq!(
        game.apply_action(PlayerId(2), Action::Call),
        Err(GameError::IllegalAction)
    );
    assert_eq!(
        game.apply_action(PlayerId(2), Action::Bet { total: Chips(1) }),
        Err(GameError::IllegalAction)
    );
    assert_eq!(
        game.apply_action(PlayerId(2), Action::RaiseTo { total: Chips(2) }),
        Err(GameError::IllegalAction)
    );

    game.apply_action(PlayerId(2), Action::Bet { total: Chips(2) })
        .unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));
    let legal = game.legal_actions_for_current_player().unwrap();
    assert_eq!(legal.to_call, Chips(2));
    assert!(!legal.can_check);
    assert_eq!(legal.min_raise_to, Some(Chips(4)));
    assert_eq!(legal.max_raise_to, Some(Chips(94)));
    assert_eq!(
        game.apply_action(PlayerId(3), Action::RaiseTo { total: Chips(3) }),
        Err(GameError::IllegalAction)
    );
}

#[test]
fn short_stack_call_becomes_all_in() {
    let mut game = three_handed((100, 5, 100));
    game.start_hand(full_deck()).unwrap();
    game.apply_action(PlayerId(1), Action::RaiseTo { total: Chips(10) })
        .unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));

    let legal = game.legal_actions_for_current_player().unwrap();
    assert_eq!(legal.to_call, Chips(9));
    assert_eq!(legal.max_raise_to, None);
    let events = game.apply_action(PlayerId(2), Action::Call).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        poker_core::Event::ActionTaken {
            player: PlayerId(2),
            paid: Chips(4),
            ..
        }
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        poker_core::Event::PlayerAllIn {
            player: PlayerId(2)
        }
    )));

    let view = game.public_view(None).unwrap();
    let short = view
        .players
        .iter()
        .find(|player| player.id == PlayerId(2))
        .unwrap();
    assert!(short.all_in);
    assert_eq!(short.stack, Chips(0));
    assert_eq!(short.street_contribution, Chips(5));
    assert_eq!(short.total_contribution, Chips(5));

    game.apply_action(PlayerId(3), Action::Call).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));
    assert_eq!(game.public_view(None).unwrap().street, Street::Flop);
}

#[test]
fn short_blind_all_in_still_receives_cards_and_skips_action() {
    let mut game = three_handed((100, 1, 100));
    game.start_hand(full_deck()).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));

    let view = game.public_view(None).unwrap();
    let short = view
        .players
        .iter()
        .find(|player| player.id == PlayerId(2))
        .unwrap();
    assert!(short.all_in);
    assert!(!short.folded);
    assert_eq!(short.total_contribution, Chips(1));
    assert!(game.hole_cards_for(PlayerId(2)).unwrap().is_some());
    assert!(game
        .public_view(Some(PlayerId(2)))
        .unwrap()
        .players
        .iter()
        .find(|player| player.id == PlayerId(2))
        .unwrap()
        .hole_cards
        .is_some());

    game.apply_action(PlayerId(1), Action::Call).unwrap();
    game.apply_action(PlayerId(3), Action::Check).unwrap();
    assert_eq!(game.public_view(None).unwrap().street, Street::Flop);
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));

    for _ in 0..3 {
        game.apply_action(PlayerId(3), Action::Check).unwrap();
        game.apply_action(PlayerId(1), Action::Check).unwrap();
    }
    assert!(game.last_result().is_some());
    assert_eq!(stack_sum(&game), 201);
}

#[test]
fn full_raise_reopens_raising_for_prior_actor() {
    let mut game = three_handed((100, 100, 100));
    game.start_hand(full_deck()).unwrap();
    game.apply_action(PlayerId(1), Action::RaiseTo { total: Chips(6) })
        .unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));
    let legal = game.legal_actions_for_current_player().unwrap();
    assert_eq!(legal.min_raise_to, Some(Chips(10)));
    game.apply_action(PlayerId(2), Action::RaiseTo { total: Chips(10) })
        .unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));
    game.apply_action(PlayerId(3), Action::Call).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));

    let legal = game.legal_actions_for_current_player().unwrap();
    assert_eq!(legal.to_call, Chips(4));
    assert_eq!(legal.min_raise_to, Some(Chips(14)));
    assert_eq!(legal.max_raise_to, Some(Chips(100)));
    game.apply_action(PlayerId(1), Action::RaiseTo { total: Chips(14) })
        .unwrap();
    game.apply_action(PlayerId(2), Action::Fold).unwrap();
    game.apply_action(PlayerId(3), Action::Fold).unwrap();

    let result = game.last_result().unwrap();
    assert_eq!(result.awards.len(), 1);
    assert_eq!(result.awards[0].amount, Chips(34));
    assert_eq!(result.awards[0].winners, vec![PlayerId(1)]);
    assert_eq!(stack_sum(&game), 300);
}

#[test]
fn short_all_in_raise_does_not_reopen_prior_raiser() {
    let mut game = three_handed((100, 8, 100));
    game.start_hand(full_deck()).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));
    game.apply_action(PlayerId(1), Action::RaiseTo { total: Chips(6) })
        .unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));
    game.apply_action(PlayerId(2), Action::AllIn).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));

    let legal = game.legal_actions_for_current_player().unwrap();
    assert_eq!(legal.to_call, Chips(6));
    assert_eq!(legal.min_raise_to, Some(Chips(12)));
    game.apply_action(PlayerId(3), Action::Call).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));

    let legal = game.legal_actions_for_current_player().unwrap();
    assert_eq!(legal.to_call, Chips(2));
    assert_eq!(legal.min_raise_to, None);
    assert_eq!(legal.max_raise_to, None);
    assert_eq!(
        game.apply_action(PlayerId(1), Action::RaiseTo { total: Chips(20) }),
        Err(GameError::IllegalAction)
    );
    game.apply_action(PlayerId(1), Action::Call).unwrap();
    assert_eq!(game.public_view(None).unwrap().street, Street::Flop);
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));
}

#[test]
fn raising_is_blocked_when_all_opponents_are_all_in() {
    let mut game = heads_up((100, 2));
    game.start_hand(full_deck()).unwrap();
    let legal = game.legal_actions_for_current_player().unwrap();
    assert_eq!(legal.to_call, Chips(1));
    assert!(legal.can_call);
    assert_eq!(legal.min_raise_to, None);
    assert_eq!(legal.max_raise_to, None);
    assert_eq!(
        game.apply_action(PlayerId(1), Action::RaiseTo { total: Chips(4) }),
        Err(GameError::IllegalAction)
    );
    assert_eq!(
        game.apply_action(PlayerId(1), Action::AllIn),
        Err(GameError::IllegalAction)
    );

    let events = game.apply_action(PlayerId(1), Action::Call).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        poker_core::Event::BoardDealt { cards } if cards.len() == 5
    )));
    assert!(game.last_result().is_some());
    assert_eq!(game.current_actor(), Err(GameError::HandNotRunning));
    assert_eq!(stack_sum(&game), 102);
}

type ThreeWayShowdown = (Vec<PlayerId>, Vec<(PlayerId, [Card; 2])>, Vec<Card>);

fn three_way_showdown_cards() -> ThreeWayShowdown {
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
    (vec![PlayerId(2), PlayerId(3), PlayerId(1)], holes, board)
}

#[test]
fn side_pots_layer_contributions_by_level() {
    let (deal_order, holes, board) = three_way_showdown_cards();
    let deck = rigged_deck(&deal_order, &holes, &board);
    let mut game = three_handed((10, 20, 50));
    game.start_hand(deck).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));
    game.apply_action(PlayerId(1), Action::AllIn).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));
    game.apply_action(PlayerId(2), Action::AllIn).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));
    let legal = game.legal_actions_for_current_player().unwrap();
    assert_eq!(legal.to_call, Chips(18));
    assert_eq!(legal.max_raise_to, None);
    let events = game.apply_action(PlayerId(3), Action::Call).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        poker_core::Event::BoardDealt { cards } if cards.len() == 5
    )));

    let result = game.last_result().unwrap();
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
    assert!(result.ranks[&PlayerId(1)] > result.ranks[&PlayerId(2)]);
    assert!(result.ranks[&PlayerId(2)] > result.ranks[&PlayerId(3)]);
    assert_eq!(result.ranks.len(), 3);
    assert_eq!(
        game.players()
            .iter()
            .map(|p| (p.id, p.stack))
            .collect::<Vec<_>>(),
        vec![
            (PlayerId(1), Chips(30)),
            (PlayerId(2), Chips(20)),
            (PlayerId(3), Chips(30)),
        ]
    );
    assert_eq!(stack_sum(&game), 80);
}

#[test]
fn folded_contributor_stays_in_the_pot() {
    let (deal_order, holes, board) = three_way_showdown_cards();
    let deck = rigged_deck(&deal_order, &holes, &board);
    let mut game = three_handed((100, 100, 100));
    game.start_hand(deck).unwrap();
    game.apply_action(PlayerId(1), Action::RaiseTo { total: Chips(6) })
        .unwrap();
    game.apply_action(PlayerId(2), Action::Call).unwrap();
    game.apply_action(PlayerId(3), Action::Call).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));
    game.apply_action(PlayerId(2), Action::Bet { total: Chips(10) })
        .unwrap();
    game.apply_action(PlayerId(3), Action::Call).unwrap();
    assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));
    game.apply_action(PlayerId(1), Action::Fold).unwrap();

    for _ in 0..2 {
        assert_eq!(game.current_actor().unwrap(), Some(PlayerId(2)));
        game.apply_action(PlayerId(2), Action::Check).unwrap();
        assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));
        game.apply_action(PlayerId(3), Action::Check).unwrap();
    }
    assert!(game.last_result().is_some());

    let result = game.last_result().unwrap();
    assert_eq!(
        result
            .awards
            .iter()
            .map(|award| (award.amount, award.winners.clone()))
            .collect::<Vec<_>>(),
        vec![
            (Chips(18), vec![PlayerId(2)]),
            (Chips(20), vec![PlayerId(2)]),
        ]
    );
    assert!(!result.ranks.contains_key(&PlayerId(1)));
    assert_eq!(result.ranks.len(), 2);
    assert_eq!(
        game.players()
            .iter()
            .map(|p| (p.id, p.stack))
            .collect::<Vec<_>>(),
        vec![
            (PlayerId(1), Chips(94)),
            (PlayerId(2), Chips(122)),
            (PlayerId(3), Chips(84)),
        ]
    );
    assert_eq!(stack_sum(&game), 300);
}

#[test]
fn tied_winners_split_pots_and_odd_chip_goes_left_of_button() {
    let board = vec![
        c(Rank::Ten, Suit::Hearts),
        c(Rank::Jack, Suit::Hearts),
        c(Rank::Queen, Suit::Hearts),
        c(Rank::King, Suit::Hearts),
        c(Rank::Ace, Suit::Hearts),
    ];
    let holes = vec![
        (
            PlayerId(1),
            [c(Rank::Two, Suit::Clubs), c(Rank::Three, Suit::Clubs)],
        ),
        (
            PlayerId(2),
            [c(Rank::Four, Suit::Clubs), c(Rank::Five, Suit::Clubs)],
        ),
        (
            PlayerId(3),
            [c(Rank::Six, Suit::Clubs), c(Rank::Seven, Suit::Clubs)],
        ),
    ];
    let deck = rigged_deck(&[PlayerId(2), PlayerId(3), PlayerId(1)], &holes, &board);
    let mut game = three_handed((100, 100, 100));
    game.start_hand(deck).unwrap();
    game.apply_action(PlayerId(1), Action::Call).unwrap();
    game.apply_action(PlayerId(2), Action::Fold).unwrap();
    game.apply_action(PlayerId(3), Action::Check).unwrap();

    for _ in 0..3 {
        assert_eq!(game.current_actor().unwrap(), Some(PlayerId(3)));
        game.apply_action(PlayerId(3), Action::Check).unwrap();
        assert_eq!(game.current_actor().unwrap(), Some(PlayerId(1)));
        game.apply_action(PlayerId(1), Action::Check).unwrap();
    }
    assert!(game.last_result().is_some());

    let result = game.last_result().unwrap();
    assert_eq!(
        result
            .awards
            .iter()
            .map(|award| (award.amount, award.winners.clone()))
            .collect::<Vec<_>>(),
        vec![
            (Chips(3), vec![PlayerId(3), PlayerId(1)]),
            (Chips(2), vec![PlayerId(3), PlayerId(1)]),
        ]
    );
    assert_eq!(result.ranks.len(), 2);
    assert!(result
        .ranks
        .values()
        .all(|rank| rank.category == Category::StraightFlush));
    assert_eq!(
        game.players()
            .iter()
            .map(|p| (p.id, p.stack))
            .collect::<Vec<_>>(),
        vec![
            (PlayerId(1), Chips(100)),
            (PlayerId(2), Chips(99)),
            (PlayerId(3), Chips(101)),
        ]
    );
    assert_eq!(stack_sum(&game), 300);
}

#[test]
fn tied_heads_up_pot_splits_evenly_in_award_order() {
    let board = vec![
        c(Rank::Ten, Suit::Hearts),
        c(Rank::Jack, Suit::Hearts),
        c(Rank::Queen, Suit::Hearts),
        c(Rank::King, Suit::Hearts),
        c(Rank::Ace, Suit::Hearts),
    ];
    let holes = vec![
        (
            PlayerId(1),
            [c(Rank::Two, Suit::Clubs), c(Rank::Three, Suit::Clubs)],
        ),
        (
            PlayerId(2),
            [c(Rank::Four, Suit::Clubs), c(Rank::Five, Suit::Clubs)],
        ),
    ];
    let deck = rigged_deck(&[PlayerId(1), PlayerId(2)], &holes, &board);
    let mut game = heads_up((100, 100));
    game.start_hand(deck).unwrap();
    game.apply_action(PlayerId(1), Action::Call).unwrap();
    game.apply_action(PlayerId(2), Action::Check).unwrap();
    for _ in 0..3 {
        game.apply_action(PlayerId(2), Action::Check).unwrap();
        game.apply_action(PlayerId(1), Action::Check).unwrap();
    }

    let result = game.last_result().unwrap();
    assert_eq!(result.awards.len(), 1);
    assert_eq!(result.awards[0].amount, Chips(4));
    assert_eq!(result.awards[0].winners, vec![PlayerId(2), PlayerId(1)]);
    assert_eq!(stack_sum(&game), 200);
    assert!(game
        .players()
        .iter()
        .all(|player| player.stack == Chips(100)));
}

#[test]
fn action_events_report_resulting_street_totals() {
    let mut game = three_handed((100, 5, 100));
    game.start_hand(full_deck()).unwrap();
    let events = game
        .apply_action(PlayerId(1), Action::RaiseTo { total: Chips(10) })
        .unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        poker_core::Event::ActionTaken {
            player: PlayerId(1),
            total: Chips(10),
            ..
        }
    )));
    let events = game.apply_action(PlayerId(2), Action::Call).unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        poker_core::Event::ActionTaken {
            player: PlayerId(2),
            total: Chips(5),
            ..
        }
    )));
}
