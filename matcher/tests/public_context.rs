use std::sync::{Arc, Mutex};

use matcher::{
    hand_context_json, play_game, previous_hand_json, public_actions_from_events, AgentError,
    GameConfig, GamePlayer, PlayerAgent, PlayerObservation, PublicAction, PublicActionKind,
    SqliteRepository, MAX_PREVIOUS_HANDS,
};
use poker_core::{
    Action, Card, Chips, Game, HoldemRules, LegalActions, Player, PlayerId, PublicView, Rank,
    Street, Suit,
};

fn has_hole_cards_key(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(map) => {
            map.contains_key("hole_cards") || map.values().any(has_hole_cards_key)
        }
        serde_json::Value::Array(items) => items.iter().any(has_hole_cards_key),
        _ => false,
    }
}

struct RecordingAgent {
    decide: fn(&PlayerObservation) -> Action,
    records: Arc<Mutex<Vec<PlayerObservation>>>,
}

impl PlayerAgent for RecordingAgent {
    fn choose_action(&mut self, observation: &PlayerObservation) -> Result<Action, AgentError> {
        self.records.lock().unwrap().push(observation.clone());
        Ok((self.decide)(observation))
    }
}

fn run_single_hand(
    stacks: &[u64],
    policies: &[fn(&PlayerObservation) -> Action],
    seed: u64,
) -> (Vec<PlayerObservation>, matcher::GameResult) {
    assert_eq!(stacks.len(), policies.len());
    let records = Arc::new(Mutex::new(Vec::new()));
    let players = stacks
        .iter()
        .zip(policies.iter())
        .enumerate()
        .map(|(index, (_stack, decide))| GamePlayer {
            id: PlayerId((index + 1) as u64),
            name: format!("Player {}", index + 1),
            seat: (index + 1) as u16,
            agent: Box::new(RecordingAgent {
                decide: *decide,
                records: records.clone(),
            }),
        })
        .collect();
    let store = SqliteRepository::in_memory().unwrap();
    let result = play_game(
        GameConfig {
            hands: 1,
            initial_stack: Chips(*stacks.first().unwrap()),
            rules: HoldemRules {
                small_blind: Chips(1),
                big_blind: Chips(2),
            },
            seed,
        },
        players,
        &store,
    )
    .unwrap();
    let observations = records.lock().unwrap().clone();
    (observations, result)
}

fn full_hand_policy(observation: &PlayerObservation) -> Action {
    match (observation.view.street, observation.player_id) {
        (Street::Preflop, PlayerId(1)) => Action::RaiseTo { total: Chips(6) },
        (Street::Preflop, _) => Action::Call,
        (Street::Flop, PlayerId(3)) if observation.legal_actions.to_call.0 == 0 => {
            Action::Bet { total: Chips(4) }
        }
        (Street::River, PlayerId(2)) if observation.legal_actions.to_call.0 == 0 => {
            Action::Bet { total: Chips(2) }
        }
        (Street::River, _) if observation.legal_actions.to_call.0 > 0 => Action::Fold,
        _ => {
            if observation.legal_actions.can_check {
                Action::Check
            } else {
                Action::Call
            }
        }
    }
}

#[test]
fn hand_context_tracks_streets_blinds_and_every_public_action_kind() {
    let policies: [fn(&PlayerObservation) -> Action; 3] = [full_hand_policy; 3];
    let (observations, result) = run_single_hand(&[500, 500, 500], &policies, 42);
    assert_eq!(result.completed_hands, 1);

    for observation in &observations {
        assert_eq!(observation.hand.hand_number, 1);
        assert_eq!(observation.hand.hand_id.0, 1);
        assert_eq!(observation.hand.button_player_id, PlayerId(1));
        assert_eq!(observation.hand.small_blind, Chips(1));
        assert_eq!(observation.hand.big_blind, Chips(2));
        assert_eq!(observation.hand.starting_stacks.len(), 3);
        assert_eq!(
            observation
                .hand
                .starting_stacks
                .iter()
                .map(|stack| (stack.player_id, stack.seat, stack.stack))
                .collect::<Vec<_>>(),
            vec![
                (PlayerId(1), 1, Chips(500)),
                (PlayerId(2), 2, Chips(500)),
                (PlayerId(3), 3, Chips(500)),
            ]
        );
        assert!(observation.previous_hands.is_empty());

        let first_two = &observation.hand.actions[..2];
        assert_eq!(first_two[0].street, Street::Preflop);
        assert_eq!(first_two[0].player_id, PlayerId(2));
        assert_eq!(first_two[0].kind, PublicActionKind::PostSmallBlind);
        assert_eq!(first_two[0].total, Chips(1));
        assert_eq!(first_two[1].street, Street::Preflop);
        assert_eq!(first_two[1].player_id, PlayerId(3));
        assert_eq!(first_two[1].kind, PublicActionKind::PostBigBlind);
        assert_eq!(first_two[1].total, Chips(2));
    }

    assert!(observations.iter().any(|obs| obs.view.street == Street::Preflop));
    assert!(observations.iter().any(|obs| obs.view.street == Street::Flop));
    assert!(observations.iter().any(|obs| obs.view.street == Street::Turn));
    assert!(observations.iter().any(|obs| obs.view.street == Street::River));

    let final_actions = &observations
        .iter()
        .max_by_key(|obs| obs.hand.actions.len())
        .unwrap()
        .hand
        .actions;
    for kind in [
        PublicActionKind::PostSmallBlind,
        PublicActionKind::PostBigBlind,
        PublicActionKind::RaiseTo,
        PublicActionKind::Call,
        PublicActionKind::Bet,
        PublicActionKind::Check,
        PublicActionKind::Fold,
    ] {
        assert!(
            final_actions.iter().any(|action| action.kind == kind),
            "missing public action kind {kind:?} in {final_actions:?}"
        );
    }

    let raise = final_actions
        .iter()
        .find(|action| action.kind == PublicActionKind::RaiseTo)
        .unwrap();
    assert_eq!(raise.street, Street::Preflop);
    assert_eq!(raise.player_id, PlayerId(1));
    assert_eq!(raise.total, Chips(6));

    let flop_bet = final_actions
        .iter()
        .find(|action| action.kind == PublicActionKind::Bet && action.street == Street::Flop)
        .unwrap();
    assert_eq!(flop_bet.player_id, PlayerId(3));
    assert_eq!(flop_bet.total, Chips(4), "street totals reset on each street");
    assert_eq!(
        final_actions
            .iter()
            .find(|action| {
                action.kind == PublicActionKind::Call
                    && action.street == Street::Preflop
                    && action.player_id == PlayerId(2)
            })
            .unwrap()
            .total,
        Chips(6)
    );
    assert_eq!(
        final_actions
            .iter()
            .find(|action| action.kind == PublicActionKind::Check && action.street == Street::Turn)
            .unwrap()
            .total,
        Chips(0)
    );
    assert!(final_actions
        .iter()
        .any(|action| action.kind == PublicActionKind::Fold && action.street == Street::River));

    let context_json = hand_context_json(&observations.last().unwrap().hand);
    assert!(context_json["hand_number"].is_string());
    assert!(context_json["hand_id"].is_string());
    assert!(context_json["button_player_id"].is_string());
    assert!(context_json["small_blind"].is_string());
    assert!(context_json["big_blind"].is_string());
    assert!(context_json["starting_stacks"]
        .as_array()
        .unwrap()
        .iter()
        .all(|stack| stack["player_id"].is_string()
            && stack["stack"].is_string()
            && stack["seat"].is_u64()));
    assert!(context_json["actions"].as_array().unwrap().iter().all(|action| {
        action["street"].is_string()
            && action["player_id"].is_string()
            && action["kind"].is_string()
            && action["total"].is_string()
    }));
    assert!(!has_hole_cards_key(&context_json));
}

fn full_deck() -> Vec<Card> {
    let mut cards = Vec::with_capacity(52);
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
        for suit in [Suit::Clubs, Suit::Diamonds, Suit::Hearts, Suit::Spades] {
            cards.push(Card::new(rank, suit));
        }
    }
    cards
}

#[derive(Clone)]
struct DirectSnapshot {
    actor: PlayerId,
    view: PublicView,
    legal: LegalActions,
    actions: Vec<PublicAction>,
    street: Street,
}

fn run_direct_hand(
    stacks: &[u64],
    policy: fn(&DirectSnapshot) -> Action,
) -> (Vec<PublicAction>, Vec<DirectSnapshot>) {
    let mut game = Game::new(HoldemRules {
        small_blind: Chips(1),
        big_blind: Chips(2),
    })
    .unwrap();
    for (index, stack) in stacks.iter().copied().enumerate() {
        game.add_player(Player {
            id: PlayerId((index + 1) as u64),
            seat: (index + 1) as u16,
            stack: Chips(stack),
        })
        .unwrap();
    }
    let mut events = game.start_hand(full_deck()).unwrap();
    let mut snapshots = Vec::new();
    while let Ok(Some(actor)) = game.current_actor() {
        let view = game.public_view(Some(actor)).unwrap();
        let legal = game.legal_actions_for_current_player().unwrap();
        let snapshot = DirectSnapshot {
            actor,
            view: view.clone(),
            legal: legal.clone(),
            actions: public_actions_from_events(&events),
            street: view.street,
        };
        let action = policy(&snapshot);
        snapshots.push(snapshot);
        let mut action_events = game.apply_action(actor, action).unwrap();
        events.append(&mut action_events);
    }
    (public_actions_from_events(&events), snapshots)
}

fn short_all_in_policy(snapshot: &DirectSnapshot) -> Action {
    match snapshot.street {
        Street::Preflop => match snapshot.actor {
            PlayerId(1) => {
                if snapshot
                    .actions
                    .iter()
                    .any(|action| action.kind == PublicActionKind::RaiseTo)
                {
                    Action::Call
                } else {
                    Action::RaiseTo { total: Chips(6) }
                }
            }
            PlayerId(2) => Action::AllIn,
            _ => {
                if snapshot.legal.can_check {
                    Action::Check
                } else {
                    Action::Call
                }
            }
        },
        _ => {
            if snapshot.legal.can_check {
                Action::Check
            } else {
                Action::Call
            }
        }
    }
}

#[test]
fn short_all_in_and_raise_bounds_are_reflected_in_public_context() {
    let (actions, snapshots) = run_direct_hand(&[100, 8, 100], short_all_in_policy);
    assert!(!snapshots.is_empty());

    let p3_before_call = snapshots
        .iter()
        .find(|snapshot| snapshot.actor == PlayerId(3) && snapshot.street == Street::Preflop)
        .unwrap();
    assert_eq!(p3_before_call.legal.to_call, Chips(6));
    assert_eq!(p3_before_call.legal.min_raise_to, Some(Chips(12)));
    assert_eq!(p3_before_call.legal.max_raise_to, Some(Chips(100)));

    let p1_after_all_in = snapshots
        .iter()
        .filter(|snapshot| snapshot.actor == PlayerId(1) && snapshot.street == Street::Preflop)
        .nth(1)
        .unwrap();
    assert_eq!(p1_after_all_in.legal.to_call, Chips(2));
    assert_eq!(
        p1_after_all_in.legal.min_raise_to, None,
        "short all-in must not reopen raising for the prior raiser"
    );
    assert_eq!(p1_after_all_in.legal.max_raise_to, None);

    let flop = snapshots
        .iter()
        .find(|snapshot| snapshot.street == Street::Flop)
        .unwrap();
    let short_player = flop
        .view
        .players
        .iter()
        .find(|player| player.id == PlayerId(2))
        .unwrap();
    assert!(short_player.all_in);
    assert_eq!(short_player.stack, Chips(0));
    assert_eq!(short_player.total_contribution, Chips(8));
    assert_eq!(
        actions
            .iter()
            .find(|action| {
                action.player_id == PlayerId(2) && action.kind == PublicActionKind::AllIn
            })
            .unwrap()
            .total,
        Chips(8)
    );
}

fn short_call_policy(snapshot: &DirectSnapshot) -> Action {
    match (snapshot.street, snapshot.actor) {
        (Street::Preflop, PlayerId(1)) => Action::RaiseTo { total: Chips(10) },
        _ => {
            if snapshot.legal.can_check {
                Action::Check
            } else if snapshot.legal.can_call {
                Action::Call
            } else {
                Action::Fold
            }
        }
    }
}

#[test]
fn short_stack_call_uses_the_resulting_street_total_and_all_in_state() {
    let (actions, snapshots) = run_direct_hand(&[100, 5, 100], short_call_policy);
    assert!(!snapshots.is_empty());

    let after_short_call = snapshots
        .iter()
        .find(|snapshot| snapshot.actor == PlayerId(3) && snapshot.street == Street::Preflop)
        .unwrap();
    let short_call = after_short_call
        .actions
        .iter()
        .find(|action| {
            action.player_id == PlayerId(2) && action.kind == PublicActionKind::Call
        })
        .unwrap();
    assert_eq!(short_call.total, Chips(5));
    let short_player = after_short_call
        .view
        .players
        .iter()
        .find(|player| player.id == PlayerId(2))
        .unwrap();
    assert!(short_player.all_in);
    assert_eq!(short_player.stack, Chips(0));
    assert_eq!(short_player.total_contribution, Chips(5));
    assert!(actions.iter().any(|action| {
        action.player_id == PlayerId(2) && action.kind == PublicActionKind::Call
    }));
}

fn call_check_policy(observation: &PlayerObservation) -> Action {
    if observation.legal_actions.can_check {
        Action::Check
    } else {
        Action::Call
    }
}

#[test]
fn six_max_current_hand_context_includes_all_seats_and_own_cards_only() {
    let policies: [fn(&PlayerObservation) -> Action; 6] = [call_check_policy; 6];
    let (observations, result) = run_single_hand(&[100; 6], &policies, 11);
    assert_eq!(result.completed_hands, 1);
    assert_eq!(observations.len(), 24);

    for observation in &observations {
        assert_eq!(observation.hand.starting_stacks.len(), 6);
        assert_eq!(observation.view.players.len(), 6);
        assert_eq!(
            observation
                .view
                .players
                .iter()
                .filter(|player| player.hole_cards.is_some())
                .map(|player| player.id)
                .collect::<Vec<_>>(),
            vec![observation.player_id]
        );
        let context = hand_context_json(&observation.hand);
        assert!(!has_hole_cards_key(&context));
    }

    let flop_observation = observations
        .iter()
        .find(|obs| obs.view.street == Street::Flop)
        .unwrap();
    let preflop_actions = &flop_observation.hand.actions;
    assert_eq!(preflop_actions.len(), 8);
    assert_eq!(
        preflop_actions
            .iter()
            .filter(|action| action.kind == PublicActionKind::Call)
            .count(),
        5
    );
    assert_eq!(
        preflop_actions
            .iter()
            .filter(|action| action.kind == PublicActionKind::Check)
            .count(),
        1
    );
}

fn folder_policy(_observation: &PlayerObservation) -> Action {
    Action::Fold
}

fn station_policy(observation: &PlayerObservation) -> Action {
    if observation.legal_actions.can_check {
        Action::Check
    } else {
        Action::Call
    }
}

#[test]
fn previous_hands_are_bounded_public_summaries_including_unobserved_actions() {
    let records = Arc::new(Mutex::new(Vec::new()));
    let policies: [fn(&PlayerObservation) -> Action; 3] =
        [folder_policy, station_policy, station_policy];
    let players = policies
        .iter()
        .enumerate()
        .map(|(index, decide)| GamePlayer {
            id: PlayerId((index + 1) as u64),
            name: format!("Player {}", index + 1),
            seat: (index + 1) as u16,
            agent: Box::new(RecordingAgent {
                decide: *decide,
                records: records.clone(),
            }),
        })
        .collect();
    let store = SqliteRepository::in_memory().unwrap();
    let hands = MAX_PREVIOUS_HANDS as u32 + 4;
    let result = play_game(
        GameConfig {
            hands,
            initial_stack: Chips(1_000),
            rules: HoldemRules {
                small_blind: Chips(1),
                big_blind: Chips(2),
            },
            seed: 123,
        },
        players,
        &store,
    )
    .unwrap();
    assert_eq!(result.completed_hands, hands);

    let observations = records.lock().unwrap().clone();
    let folder = observations
        .iter()
        .filter(|obs| obs.player_id == PlayerId(1))
        .collect::<Vec<_>>();
    assert_eq!(folder.len(), hands as usize);

    for (index, observation) in folder.iter().enumerate() {
        let hand_number = index as u32 + 1;
        assert_eq!(observation.hand.hand_number, hand_number);
        let expected_len = (hand_number - 1).min(MAX_PREVIOUS_HANDS as u32) as usize;
        assert_eq!(observation.previous_hands.len(), expected_len);
        if expected_len > 0 {
            assert_eq!(
                observation.previous_hands.last().unwrap().hand_number,
                hand_number - 1
            );
            let hand_numbers = observation
                .previous_hands
                .iter()
                .map(|hand| hand.hand_number)
                .collect::<Vec<_>>();
            let first = hand_number - expected_len as u32;
            assert_eq!(
                hand_numbers,
                (first..hand_number).collect::<Vec<_>>(),
                "previous hands are chronological and bounded"
            );
        }
    }

    let second_hand_context = folder[1].previous_hands.first().unwrap();
    assert_eq!(second_hand_context.hand_number, 1);
    assert_eq!(second_hand_context.board.len(), 5);
    assert!(second_hand_context
        .actions
        .iter()
        .any(|action| action.kind == PublicActionKind::Fold && action.player_id == PlayerId(1)));
    assert!(second_hand_context
        .actions
        .iter()
        .any(|action| action.street == Street::River
            && action.kind == PublicActionKind::Check
            && action.player_id != PlayerId(1)));
    assert_eq!(
        second_hand_context
            .starting_stacks
            .iter()
            .map(|stack| stack.stack.0)
            .sum::<u64>(),
        second_hand_context
            .final_stacks
            .iter()
            .map(|stack| stack.stack.0)
            .sum::<u64>()
    );

    let last_observation = folder.last().unwrap();
    assert_eq!(last_observation.previous_hands.len(), MAX_PREVIOUS_HANDS);
    assert_eq!(
        last_observation
            .previous_hands
            .first()
            .unwrap()
            .hand_number,
        hands - MAX_PREVIOUS_HANDS as u32
    );
    for previous in &last_observation.previous_hands {
        let value = previous_hand_json(previous);
        assert!(value["hand_number"].is_string());
        assert!(value["hand_id"].is_string());
        assert!(value["button_player_id"].is_string());
        assert!(value["small_blind"].is_string());
        assert!(value["big_blind"].is_string());
        assert!(value["board"]
            .as_array()
            .unwrap()
            .iter()
            .all(serde_json::Value::is_string));
        assert!(value["actions"].as_array().unwrap().iter().all(|action| {
            action["street"].is_string()
                && action["player_id"].is_string()
                && action["kind"].is_string()
                && action["total"].is_string()
        }));
        assert!(value["awards"].as_array().unwrap().iter().all(|award| {
            award["amount"].is_string()
                && award["winners"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(serde_json::Value::is_string)
        }));
        assert!(value["final_stacks"].as_array().unwrap().iter().all(|stack| {
            stack["player_id"].is_string()
                && stack["seat"].is_u64()
                && stack["stack"].is_string()
        }));
        assert!(!has_hole_cards_key(&value));
        assert!(value.get("ranks").is_none());
    }
}
