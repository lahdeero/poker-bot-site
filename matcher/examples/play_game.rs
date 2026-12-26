use poker_core::{Action, Chips, HoldemRules, PlayerId};
use matcher::{
    play_game, AgentError, GameConfig, GamePlayer, PlayerAgent, PlayerObservation, SqliteRepository,
};

struct CheckCall;
impl PlayerAgent for CheckCall {
    fn choose_action(&mut self, observation: &PlayerObservation) -> Result<Action, AgentError> {
        Ok(if observation.legal_actions.can_check {
            Action::Check
        } else {
            Action::Call
        })
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let store = SqliteRepository::in_memory()?;
    let players = vec![
        GamePlayer {
            id: PlayerId(1),
            name: "Ada".into(),
            seat: 1,
            agent: Box::new(CheckCall),
        },
        GamePlayer {
            id: PlayerId(2),
            name: "Turing".into(),
            seat: 2,
            agent: Box::new(CheckCall),
        },
    ];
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
    )?;
    println!(
        "completed {} of {} hands",
        result.completed_hands, result.requested_hands
    );
    println!("final stacks: {:?}", result.final_stacks);
    Ok(())
}
