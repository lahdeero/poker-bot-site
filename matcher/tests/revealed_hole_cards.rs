use std::collections::HashMap;

use matcher::{
    play_game, revealed_hole_cards, AgentError, GameConfig, GamePlayer, HandSummary,
    PlayerAgent, PlayerObservation, SqliteRepository,
};
use poker_core::{Action, Chips, Event, HoldemRules, PlayerId};

struct CheckCallAgent;

impl PlayerAgent for CheckCallAgent {
    fn choose_action(&mut self, observation: &PlayerObservation) -> Result<Action, AgentError> {
        Ok(if observation.legal_actions.can_check {
            Action::Check
        } else {
            Action::Call
        })
    }
}

fn stacks_before(hands: &[HandSummary], index: usize, initial: &[(u64, u16, u64)]) -> Vec<(u64, u16, u64)> {
    let mut stacks: HashMap<u64, (u16, u64)> = initial
        .iter()
        .map(|(id, seat, stack)| (*id, (*seat, *stack)))
        .collect();
    for hand in &hands[..index] {
        let mut contributions: HashMap<u64, u64> = HashMap::new();
        for event in &hand.events {
            match event {
                Event::BlindPosted { player, amount, .. } => {
                    *contributions.entry(player.0).or_insert(0) += amount.0;
                }
                Event::ActionTaken { player, paid, .. } => {
                    *contributions.entry(player.0).or_insert(0) += paid.0;
                }
                _ => {}
            }
        }
        for (id, amount) in contributions {
            stacks.get_mut(&id).unwrap().1 -= amount;
        }
        for award in &hand.result.awards {
            let count = award.winners.len() as u64;
            let share = award.amount.0 / count;
            let remainder = award.amount.0 % count;
            for (position, winner) in award.winners.iter().enumerate() {
                stacks.get_mut(&winner.0).unwrap().1 += share + u64::from((position as u64) < remainder);
            }
        }
    }
    let mut result: Vec<_> = stacks
        .into_iter()
        .map(|(id, (seat, stack))| (id, seat, stack))
        .collect();
    result.sort_by_key(|(_, seat, _)| *seat);
    result
}

#[test]
fn recovers_hole_cards_for_every_completed_hand_from_seed_and_stacks() {
    let initial = vec![(101, 0, 100), (102, 1, 100), (201, 2, 100)];
    let players = initial
        .iter()
        .map(|(id, seat, _)| GamePlayer {
            id: PlayerId(*id),
            name: format!("Player {id}"),
            seat: *seat,
            agent: Box::new(CheckCallAgent),
        })
        .collect();
    let store = SqliteRepository::in_memory().unwrap();
    let result = play_game(
        GameConfig {
            hands: 3,
            initial_stack: Chips(100),
            rules: HoldemRules {
                small_blind: Chips(1),
                big_blind: Chips(2),
            },
            seed: 42,
        },
        players,
        &store,
    )
    .unwrap();
    assert_eq!(result.hands.len(), 3);
    for (index, hand) in result.hands.iter().enumerate() {
        let starting = stacks_before(&result.hands, index, &initial);
        let recovered = revealed_hole_cards(42, hand.number, hand.button.0, &starting)
            .into_iter()
            .map(|(player_id, cards)| (PlayerId(player_id), cards))
            .collect::<Vec<_>>();
        assert_eq!(recovered, hand.hole_cards, "hand {index}");
    }
    assert_eq!(revealed_hole_cards(42, 0, 101, &initial), vec![]);
    assert_eq!(revealed_hole_cards(42, 1, 999, &initial), vec![]);
    assert_eq!(
        revealed_hole_cards(42, 1, 101, &[(101, 0, 0), (102, 1, 0), (201, 2, 0)]),
        vec![]
    );
}
