use matcher::{
    AgentError, GameConfig, GamePlayer, GameResult, HandContext, HandControl, HandSummary,
    MatchRepository, PlayerAgent, PlayerObservation, SqliteRepository, StopReason,
};
use poker_core::{Action, Chips, Event, Game, HoldemRules, Player, PlayerId};
use std::sync::{Arc, Mutex};

struct FoldAgent;
impl PlayerAgent for FoldAgent {
    fn choose_action(&mut self, _observation: &PlayerObservation) -> Result<Action, AgentError> {
        Ok(Action::Fold)
    }
}

struct LeaveAgent {
    leave_after_action: bool,
}
impl PlayerAgent for LeaveAgent {
    fn choose_action(&mut self, _observation: &PlayerObservation) -> Result<Action, AgentError> {
        self.leave_after_action = true;
        Ok(Action::Fold)
    }
    fn take_leave_request(&mut self) -> bool {
        std::mem::take(&mut self.leave_after_action)
    }
}

struct ObservedRepository {
    inner: SqliteRepository,
    leave_before: Option<u32>,
    seen_hand_numbers: Arc<Mutex<Vec<u32>>>,
    seen_state_count: Arc<Mutex<usize>>,
}

impl MatchRepository for ObservedRepository {
    fn begin_game(&self, config: &GameConfig, players: &[GamePlayer]) -> Result<i64, String> {
        self.inner.begin_game(config, players)
    }
    fn record_hand(&self, game_id: i64, hand: &HandSummary, players: &[Player]) -> Result<(), String> {
        self.inner.record_hand(game_id, hand, players)
    }
    fn finish_game(&self, game_id: i64, result: &GameResult) -> Result<(), String> {
        self.inner.finish_game(game_id, result)
    }
    fn before_hand(&self, _game_id: i64, next_hand_number: u32) -> Result<HandControl, String> {
        self.seen_hand_numbers.lock().unwrap().push(next_hand_number);
        if self.leave_before == Some(next_hand_number) {
            Ok(HandControl::Leave)
        } else {
            Ok(HandControl::Continue)
        }
    }
    fn on_hand_state(&self, _game_id: i64, _hand: &HandContext, _game: &Game, _events: &[Event]) -> Result<(), String> {
        *self.seen_state_count.lock().unwrap() += 1;
        Ok(())
    }
}

fn config(hands: u32) -> GameConfig {
    GameConfig {
        hands,
        initial_stack: Chips(100),
        rules: HoldemRules { small_blind: Chips(1), big_blind: Chips(2) },
        seed: 42,
    }
}

fn players(first: Box<dyn PlayerAgent>, second: Box<dyn PlayerAgent>) -> Vec<GamePlayer> {
    vec![
        GamePlayer { id: PlayerId(101), name: "One".into(), seat: 0, agent: first },
        GamePlayer { id: PlayerId(102), name: "Two".into(), seat: 1, agent: second },
    ]
}

#[test]
fn between_hands_hook_stops_before_next_hand_with_player_left() {
    let path = std::env::temp_dir().join(format!("matcher-play-gate-{}-{}.sqlite", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let inner = SqliteRepository::open(&path).unwrap();
    let seen_hand_numbers = Arc::new(Mutex::new(Vec::new()));
    let seen_state_count = Arc::new(Mutex::new(0));
    let repository = ObservedRepository {
        inner,
        leave_before: Some(2),
        seen_hand_numbers: seen_hand_numbers.clone(),
        seen_state_count: seen_state_count.clone(),
    };
    let result = matcher::play_game(config(3), players(Box::new(FoldAgent), Box::new(FoldAgent)), &repository).unwrap();
    assert_eq!(result.stop_reason, StopReason::PlayerLeft);
    assert_eq!(result.completed_hands, 1);
    assert_eq!(*seen_hand_numbers.lock().unwrap(), vec![2]);
    assert!(*seen_state_count.lock().unwrap() > 0);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn cooperative_agent_leave_stops_after_current_hand_settles() {
    let path = std::env::temp_dir().join(format!("matcher-play-agent-leave-{}-{}.sqlite", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let inner = SqliteRepository::open(&path).unwrap();
    let repository = ObservedRepository {
        inner,
        leave_before: None,
        seen_hand_numbers: Arc::new(Mutex::new(Vec::new())),
        seen_state_count: Arc::new(Mutex::new(0)),
    };
    let result = matcher::play_game(
        config(3),
        players(Box::new(LeaveAgent { leave_after_action: false }), Box::new(FoldAgent)),
        &repository,
    )
    .unwrap();
    assert_eq!(result.stop_reason, StopReason::PlayerLeft);
    assert_eq!(result.completed_hands, 1);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn default_repository_hooks_keep_bot_only_games_unchanged() {
    let repository = SqliteRepository::in_memory().unwrap();
    let result = matcher::play_game(config(2), players(Box::new(FoldAgent), Box::new(FoldAgent)), &repository).unwrap();
    assert_eq!(result.stop_reason, StopReason::RequestedHandsComplete);
    assert_eq!(result.completed_hands, 2);
}
