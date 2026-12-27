//! Coordinates seeded multi-hand Hold'em games using `poker-core` as the rules authority.
//! Persistence is provided by [`SqliteRepository`]; agents are supplied at runtime.

use poker_core::{
    Action, Card, Chips, Event, Game, GameError, HandId, HandResult, HoldemRules, LegalActions,
    Player, PlayerId, PotAward, PublicView, Rank, Street, Suit,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct GameConfig {
    pub hands: u32,
    pub initial_stack: Chips,
    pub rules: HoldemRules,
    pub seed: u64,
}

pub struct GamePlayer {
    pub id: PlayerId,
    pub name: String,
    pub seat: u16,
    pub agent: Box<dyn PlayerAgent>,
}

/// Maximum number of completed public hand summaries retained for bot context.
pub const MAX_PREVIOUS_HANDS: usize = 10;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicPlayerStack {
    pub player_id: PlayerId,
    pub seat: u16,
    pub stack: Chips,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PublicActionKind {
    PostSmallBlind,
    PostBigBlind,
    Fold,
    Check,
    Call,
    Bet,
    RaiseTo,
    AllIn,
}

impl PublicActionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PostSmallBlind => "post_small_blind",
            Self::PostBigBlind => "post_big_blind",
            Self::Fold => "fold",
            Self::Check => "check",
            Self::Call => "call",
            Self::Bet => "bet",
            Self::RaiseTo => "raise_to",
            Self::AllIn => "all_in",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicAction {
    pub street: Street,
    pub player_id: PlayerId,
    pub kind: PublicActionKind,
    /// The player's resulting contribution on `street` after the action.
    pub total: Chips,
}

/// Public metadata and ordered public actions for the current hand.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HandContext {
    pub hand_number: u32,
    pub hand_id: HandId,
    pub button_player_id: PlayerId,
    pub small_blind: Chips,
    pub big_blind: Chips,
    pub starting_stacks: Vec<PublicPlayerStack>,
    pub actions: Vec<PublicAction>,
}

/// Bounded public summary of a completed hand, without hole cards or private ranks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviousHandSummary {
    pub hand_number: u32,
    pub hand_id: HandId,
    pub button_player_id: PlayerId,
    pub small_blind: Chips,
    pub big_blind: Chips,
    pub starting_stacks: Vec<PublicPlayerStack>,
    pub board: Vec<Card>,
    pub actions: Vec<PublicAction>,
    pub awards: Vec<PotAward>,
    pub final_stacks: Vec<PublicPlayerStack>,
}

#[derive(Clone, Debug)]
pub struct PlayerObservation {
    pub player_id: PlayerId,
    pub view: PublicView,
    pub legal_actions: LegalActions,
    pub hand: HandContext,
    pub previous_hands: Vec<PreviousHandSummary>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AgentError(pub String);
impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for AgentError {}

pub trait PlayerAgent: Send {
    fn choose_action(&mut self, observation: &PlayerObservation) -> Result<Action, AgentError>;

    /// Returns true when the agent wants to stop after the current hand settles.
    fn take_leave_request(&mut self) -> bool {
        false
    }
}

/// Control returned by the between-hands repository hook.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HandControl {
    Continue,
    Leave,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StopReason {
    RequestedHandsComplete,
    FewerThanTwoPlayersWithChips,
    PlayerLeft,
}

#[derive(Clone, Debug)]
pub struct HandSummary {
    pub number: u32,
    pub id: HandId,
    /// Stable per-hand identifier persisted in `hands.uuid` and exposed to the UI.
    pub uuid: String,
    pub button: PlayerId,
    pub result: HandResult,
    pub events: Vec<Event>,
    /// Revealed hole cards for completed-hand review in the local Admin UI.
    pub hole_cards: Vec<(PlayerId, [Card; 2])>,
}

#[derive(Clone, Debug)]
pub struct GameResult {
    pub requested_hands: u32,
    pub completed_hands: u32,
    pub seed: u64,
    pub initial_stack: Chips,
    pub rules: HoldemRules,
    pub stop_reason: StopReason,
    pub final_stacks: Vec<(PlayerId, Chips)>,
    pub hands: Vec<HandSummary>,
}

#[derive(Debug)]
pub enum MatchError {
    InvalidConfig(&'static str),
    DuplicatePlayer(PlayerId),
    DuplicateSeat(u16),
    Agent {
        hand: u32,
        player: PlayerId,
        source: AgentError,
    },
    Core {
        hand: u32,
        player: Option<PlayerId>,
        source: GameError,
    },
    Persistence(String),
}
impl fmt::Display for MatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for MatchError {}

/// A small deterministic xorshift stream with Fisher-Yates shuffling. The same seed
/// always produces the same deck sequence, independent of platform RNG providers.
#[derive(Clone, Copy)]
struct DeckRng(u64);
impl DeckRng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn deck(&mut self) -> Vec<Card> {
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
        for i in (1..cards.len()).rev() {
            let j = (self.next() as usize) % (i + 1);
            cards.swap(i, j);
        }
        cards
    }
}

fn public_stacks(players: &[Player]) -> Vec<PublicPlayerStack> {
    let mut stacks = players
        .iter()
        .map(|player| PublicPlayerStack {
            player_id: player.id,
            seat: player.seat,
            stack: player.stack,
        })
        .collect::<Vec<_>>();
    stacks.sort_by_key(|stack| stack.seat);
    stacks
}

pub fn public_actions_from_events(events: &[Event]) -> Vec<PublicAction> {
    let mut street = Street::Preflop;
    let mut actions = Vec::new();
    for event in events {
        match event {
            Event::BlindPosted {
                player,
                amount,
                big,
            } => actions.push(PublicAction {
                street: Street::Preflop,
                player_id: *player,
                kind: if *big {
                    PublicActionKind::PostBigBlind
                } else {
                    PublicActionKind::PostSmallBlind
                },
                total: *amount,
            }),
            Event::ActionTaken {
                player,
                action,
                total,
                ..
            } => actions.push(PublicAction {
                street,
                player_id: *player,
                kind: match action {
                    Action::Fold => PublicActionKind::Fold,
                    Action::Check => PublicActionKind::Check,
                    Action::Call => PublicActionKind::Call,
                    Action::Bet { .. } => PublicActionKind::Bet,
                    Action::RaiseTo { .. } => PublicActionKind::RaiseTo,
                    Action::AllIn => PublicActionKind::AllIn,
                },
                total: *total,
            }),
            Event::StreetAdvanced { street: next } => street = *next,
            _ => {}
        }
    }
    actions
}

fn final_board(events: &[Event]) -> Vec<Card> {
    events
        .iter()
        .rev()
        .find_map(|event| match event {
            Event::BoardDealt { cards } => Some(cards.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Reconstructs the hole cards dealt in a completed hand from the game seed and
/// recorded button/starting stacks. Older stored hands predate persisted
/// revealed hole cards; the deck stream is deterministic per hand number.
pub fn revealed_hole_cards(
    seed: u64,
    hand_number: u32,
    button_player_id: u64,
    players: &[(u64, u16, u64)],
) -> Vec<(u64, [Card; 2])> {
    if hand_number == 0 || players.len() < 2 {
        return Vec::new();
    }
    let mut order = players.to_vec();
    order.sort_by_key(|(_, seat, _)| *seat);
    let live_count = order.iter().filter(|(_, _, stack)| *stack > 0).count();
    if live_count < 2 {
        return Vec::new();
    }
    let Some(button_index) = order
        .iter()
        .position(|(player_id, _, _)| *player_id == button_player_id)
    else {
        return Vec::new();
    };
    let mut rng = DeckRng(if seed == 0 { 0x9e3779b97f4a7c15 } else { seed });
    for _ in 1..hand_number {
        let _ = rng.deck();
    }
    let deck = rng.deck();
    let first_index = if live_count == 2 {
        button_index
    } else {
        (button_index + 1) % order.len()
    };
    let mut recipients = Vec::with_capacity(live_count);
    for offset in 0..order.len() {
        let (player_id, _, stack) = order[(first_index + offset) % order.len()];
        if stack > 0 {
            recipients.push(player_id);
        }
    }
    let mut holes = HashMap::new();
    for (index, player_id) in recipients.iter().enumerate() {
        holes.insert(
            *player_id,
            [deck[index], deck[recipients.len() + index]],
        );
    }
    order
        .iter()
        .filter_map(|(player_id, _, _)| holes.get(player_id).map(|cards| (*player_id, *cards)))
        .collect()
}

pub fn play_game(
    config: GameConfig,
    mut players: Vec<GamePlayer>,
    store: &dyn MatchRepository,
) -> Result<GameResult, MatchError> {
    if config.hands == 0 {
        return Err(MatchError::InvalidConfig("hands must be positive"));
    }
    if config.initial_stack.0 == 0 {
        return Err(MatchError::InvalidConfig("initial stack must be positive"));
    }
    if players.len() < 2 {
        return Err(MatchError::InvalidConfig(
            "at least two players are required",
        ));
    }
    let mut ids = HashSet::new();
    let mut seats = HashSet::new();
    for p in &players {
        if !ids.insert(p.id) {
            return Err(MatchError::DuplicatePlayer(p.id));
        }
        if !seats.insert(p.seat) {
            return Err(MatchError::DuplicateSeat(p.seat));
        }
        if p.name.trim().is_empty() {
            return Err(MatchError::InvalidConfig("player names cannot be empty"));
        }
    }
    // Validate blinds through the rules engine instead of duplicating its constraints.
    let mut game = Game::new(config.rules).map_err(|source| MatchError::Core {
        hand: 0,
        player: None,
        source,
    })?;
    players.sort_by_key(|p| p.seat);
    for p in &players {
        game.add_player(Player {
            id: p.id,
            seat: p.seat,
            stack: config.initial_stack,
        })
        .map_err(|source| MatchError::Core {
            hand: 0,
            player: Some(p.id),
            source,
        })?;
    }
    let game_id = store
        .begin_game(&config, &players)
        .map_err(MatchError::Persistence)?;
    let mut rng = DeckRng(if config.seed == 0 {
        0x9e3779b97f4a7c15
    } else {
        config.seed
    });
    let mut hands = Vec::new();
    let mut previous_hands: Vec<PreviousHandSummary> = Vec::new();
    let mut stop_reason = StopReason::RequestedHandsComplete;
    for number in 1..=config.hands {
        if game.players().iter().filter(|p| p.stack.0 > 0).count() < 2 {
            stop_reason = StopReason::FewerThanTwoPlayersWithChips;
            break;
        }
        if number > 1 {
            match store.before_hand(game_id, number).map_err(MatchError::Persistence)? {
                HandControl::Continue => {}
                HandControl::Leave => {
                    stop_reason = StopReason::PlayerLeft;
                    break;
                }
            }
        }
        let starting_stacks = public_stacks(game.players());
        let mut events = game
            .start_hand(rng.deck())
            .map_err(|source| MatchError::Core {
                hand: number,
                player: None,
                source,
            })?;
        let button = events
            .iter()
            .find_map(|e| {
                if let Event::HandStarted { button, .. } = e {
                    Some(*button)
                } else {
                    None
                }
            })
            .unwrap();
        let hole_cards = game
            .players()
            .iter()
            .filter_map(|player| {
                game.hole_cards_for(player.id)
                    .ok()
                    .flatten()
                    .map(|cards| (player.id, cards))
            })
            .collect::<Vec<_>>();
        let mut leave_requested = false;
        // `poker-core` clears the active hand on settlement, after which current_actor()
        // reports HandNotRunning; that is the normal end-of-hand signal.
        while let Ok(Some(actor)) = game.current_actor() {
            let view = game
                .public_view(Some(actor))
                .map_err(|source| MatchError::Core {
                    hand: number,
                    player: Some(actor),
                    source,
                })?;
            let legal_actions =
                game.legal_actions_for_current_player()
                    .map_err(|source| MatchError::Core {
                        hand: number,
                        player: Some(actor),
                        source,
                    })?;
            let hand_id = view.hand_id;
            let idx = players
                .iter()
                .position(|p| p.id == actor)
                .expect("game player has an agent");
            let hand_context = HandContext {
                hand_number: number,
                hand_id,
                button_player_id: button,
                small_blind: config.rules.small_blind,
                big_blind: config.rules.big_blind,
                starting_stacks: starting_stacks.clone(),
                actions: public_actions_from_events(&events),
            };
            store
                .on_hand_state(game_id, &hand_context, &game, &events)
                .map_err(MatchError::Persistence)?;
            let action = players[idx]
                .agent
                .choose_action(&PlayerObservation {
                    player_id: actor,
                    view,
                    legal_actions,
                    hand: hand_context,
                    previous_hands: previous_hands.clone(),
                })
                .map_err(|source| MatchError::Agent {
                    hand: number,
                    player: actor,
                    source,
                })?;
            let mut action_events =
                game.apply_action(actor, action)
                    .map_err(|source| MatchError::Core {
                        hand: number,
                        player: Some(actor),
                        source,
                    })?;
            events.append(&mut action_events);
            if players[idx].agent.take_leave_request() {
                leave_requested = true;
            }
        }
        let result = game
            .last_result()
            .expect("settled hand has a result")
            .clone();
        let previous_hand = PreviousHandSummary {
            hand_number: number,
            hand_id: result.hand_id,
            button_player_id: button,
            small_blind: config.rules.small_blind,
            big_blind: config.rules.big_blind,
            starting_stacks,
            board: final_board(&events),
            actions: public_actions_from_events(&events),
            awards: result.awards.clone(),
            final_stacks: public_stacks(game.players()),
        };
        previous_hands.push(previous_hand);
        if previous_hands.len() > MAX_PREVIOUS_HANDS {
            let excess = previous_hands.len() - MAX_PREVIOUS_HANDS;
            previous_hands.drain(0..excess);
        }
        let summary = HandSummary {
            number,
            id: result.hand_id,
            uuid: Uuid::new_v4().to_string(),
            button,
            result,
            events,
            hole_cards,
        };
        store
            .record_hand(game_id, &summary, game.players())
            .map_err(MatchError::Persistence)?;
        hands.push(summary);
        if leave_requested {
            stop_reason = StopReason::PlayerLeft;
            break;
        }
    }
    if stop_reason != StopReason::PlayerLeft
        && hands.len() != config.hands as usize
        && game.players().iter().filter(|p| p.stack.0 > 0).count() < 2
    {
        stop_reason = StopReason::FewerThanTwoPlayersWithChips;
    }
    let result = GameResult {
        requested_hands: config.hands,
        completed_hands: hands.len() as u32,
        seed: config.seed,
        initial_stack: config.initial_stack,
        rules: config.rules,
        stop_reason,
        final_stacks: game.players().iter().map(|p| (p.id, p.stack)).collect(),
        hands,
    };
    store
        .finish_game(game_id, &result)
        .map_err(MatchError::Persistence)?;
    Ok(result)
}

pub trait MatchRepository {
    fn begin_game(&self, config: &GameConfig, players: &[GamePlayer]) -> Result<i64, String>;
    fn record_hand(
        &self,
        game_id: i64,
        hand: &HandSummary,
        players: &[Player],
    ) -> Result<(), String>;
    fn finish_game(&self, game_id: i64, result: &GameResult) -> Result<(), String>;
    fn before_hand(&self, _game_id: i64, _next_hand_number: u32) -> Result<HandControl, String> {
        Ok(HandControl::Continue)
    }
    fn on_hand_state(
        &self,
        _game_id: i64,
        _hand: &HandContext,
        _game: &Game,
        _events: &[Event],
    ) -> Result<(), String> {
        Ok(())
    }
}

pub struct SqliteRepository {
    connection: Connection,
}
impl SqliteRepository {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, MatchError> {
        let connection = Connection::open(path).map_err(db_error)?;
        let repository = Self { connection };
        repository.migrate()?;
        Ok(repository)
    }
    pub fn in_memory() -> Result<Self, MatchError> {
        let connection = Connection::open_in_memory().map_err(db_error)?;
        let repository = Self { connection };
        repository.migrate()?;
        Ok(repository)
    }
    fn migrate(&self) -> Result<(), MatchError> {
        self.connection.execute_batch("PRAGMA foreign_keys=ON;
            CREATE TABLE IF NOT EXISTS schema_migrations(version INTEGER PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS players(id INTEGER PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'agent', created_at INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS matches(id INTEGER PRIMARY KEY, status TEXT NOT NULL DEFAULT 'running', requested_games INTEGER NOT NULL, created_at INTEGER NOT NULL, finished_at INTEGER);
            CREATE TABLE IF NOT EXISTS games(id INTEGER PRIMARY KEY, status TEXT NOT NULL, variant TEXT NOT NULL,
              requested_hands INTEGER NOT NULL, completed_hands INTEGER NOT NULL DEFAULT 0, small_blind INTEGER NOT NULL,
              big_blind INTEGER NOT NULL, initial_stack INTEGER NOT NULL, seed INTEGER NOT NULL, stop_reason TEXT,
              created_at INTEGER NOT NULL, finished_at INTEGER, match_id INTEGER REFERENCES matches(id));
            CREATE TABLE IF NOT EXISTS game_players(game_id INTEGER NOT NULL REFERENCES games(id), player_id INTEGER NOT NULL REFERENCES players(id),
              seat INTEGER NOT NULL, starting_stack INTEGER NOT NULL, final_stack INTEGER, chip_delta INTEGER,
              PRIMARY KEY(game_id, player_id), UNIQUE(game_id, seat));
            CREATE TABLE IF NOT EXISTS hands(game_id INTEGER NOT NULL REFERENCES games(id), hand_number INTEGER NOT NULL,
              uuid TEXT, core_hand_id INTEGER NOT NULL, button_player_id INTEGER NOT NULL, status TEXT NOT NULL, result_debug TEXT NOT NULL,
              event_log TEXT NOT NULL, PRIMARY KEY(game_id, hand_number));
            CREATE INDEX IF NOT EXISTS games_status_created ON games(status, created_at);
            CREATE INDEX IF NOT EXISTS game_players_player ON game_players(player_id);
            CREATE INDEX IF NOT EXISTS hands_game_order ON hands(game_id, hand_number);")
            .map_err(db_error)?;
        // Version 2 adds stable, privacy-safe JSON summaries for the BFF. Keep
        // the legacy debug columns for local diagnostics, but never expose them.
        if !has_column(&self.connection, "hands", "public_json")? {
            self.connection.execute("ALTER TABLE hands ADD COLUMN public_json TEXT", []).map_err(db_error)?;
        }
        if !has_column(&self.connection, "hands", "uuid")? {
            self.connection.execute("ALTER TABLE hands ADD COLUMN uuid TEXT", []).map_err(db_error)?;
        }
        self.backfill_hand_uuids()?;
        self.connection
            .execute("CREATE UNIQUE INDEX IF NOT EXISTS hands_uuid_unique ON hands(uuid)", [])
            .map_err(db_error)?;
        if !has_column(&self.connection, "games", "failure_message")? {
            self.connection.execute("ALTER TABLE games ADD COLUMN failure_message TEXT", []).map_err(db_error)?;
        }
        if !has_column(&self.connection, "games", "match_id")? {
            self.connection.execute("ALTER TABLE games ADD COLUMN match_id INTEGER REFERENCES matches(id)", []).map_err(db_error)?;
        }
        self.connection
            .execute(
                "INSERT OR IGNORE INTO schema_migrations(version) VALUES (1),(2),(3)",
                [],
            )
            .map_err(db_error)?;
        Ok(())
    }
    fn backfill_hand_uuids(&self) -> Result<(), MatchError> {
        let tx = self.connection.unchecked_transaction().map_err(db_error)?;
        let rowids = {
            let mut statement = tx
                .prepare("SELECT rowid FROM hands WHERE uuid IS NULL OR uuid=''")
                .map_err(db_error)?;
            let rows = statement
                .query_map([], |row| row.get::<_, i64>(0))
                .map_err(db_error)?;
            let mut rowids = Vec::new();
            for row in rows {
                rowids.push(row.map_err(db_error)?);
            }
            rowids
        };
        for rowid in rowids {
            tx.execute(
                "UPDATE hands SET uuid=?1 WHERE rowid=?2",
                params![Uuid::new_v4().to_string(), rowid],
            )
            .map_err(db_error)?;
        }
        tx.commit().map_err(db_error)
    }
    /// Register or update a stable player row. Runtime agents and credentials are never stored.
    pub fn register_player(&self, id: PlayerId, name: &str) -> Result<(), MatchError> {
        if name.trim().is_empty() {
            return Err(MatchError::InvalidConfig("player name cannot be empty"));
        }
        self.connection
            .execute(
                "INSERT INTO players(id,name,created_at) VALUES (?1,?2,?3)
          ON CONFLICT(id) DO UPDATE SET name=excluded.name",
                params![id.0 as i64, name, now()],
            )
            .map_err(db_error)?;
        Ok(())
    }
    pub fn player_name(&self, id: PlayerId) -> Result<Option<String>, MatchError> {
        self.connection
            .query_row("SELECT name FROM players WHERE id=?1", [id.0 as i64], |r| {
                r.get(0)
            })
            .optional()
            .map_err(db_error)
    }
}
fn has_column(connection: &Connection, table: &str, column: &str) -> Result<bool, MatchError> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})")).map_err(db_error)?;
    let names = statement.query_map([], |row| row.get::<_, String>(1)).map_err(db_error)?;
    for name in names {
        if name.map_err(db_error)? == column { return Ok(true); }
    }
    Ok(false)
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn db_error(e: rusqlite::Error) -> MatchError {
    MatchError::Persistence(e.to_string())
}

impl MatchRepository for SqliteRepository {
    fn begin_game(&self, config: &GameConfig, players: &[GamePlayer]) -> Result<i64, String> {
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        tx.execute("INSERT INTO games(status,variant,requested_hands,small_blind,big_blind,initial_stack,seed,created_at)
          VALUES('running','texas_holdem',?1,?2,?3,?4,?5,?6)", params![config.hands, config.rules.small_blind.0 as i64,
            config.rules.big_blind.0 as i64, config.initial_stack.0 as i64, config.seed as i64, now()]).map_err(|e| e.to_string())?;
        let id = tx.last_insert_rowid();
        for p in players {
            tx.execute("INSERT INTO players(id,name,created_at) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET name=excluded.name",
                params![p.id.0 as i64, p.name, now()]).map_err(|e| e.to_string())?;
            tx.execute("INSERT INTO game_players(game_id,player_id,seat,starting_stack) VALUES(?1,?2,?3,?4)",
                params![id, p.id.0 as i64, p.seat, config.initial_stack.0 as i64]).map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(id)
    }
    fn record_hand(
        &self,
        game_id: i64,
        hand: &HandSummary,
        players: &[Player],
    ) -> Result<(), String> {
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        tx.execute("INSERT INTO hands(game_id,hand_number,core_hand_id,button_player_id,status,result_debug,event_log,uuid)
          VALUES(?1,?2,?3,?4,'completed',?5,?6,?7)", params![game_id, hand.number, hand.id.0 as i64,
            hand.button.0 as i64, format!("{:?}", hand.result), format!("{:?}", hand.events), hand.uuid.as_str()]).map_err(|e| e.to_string())?;
        let public_json = public_hand_json(hand, players);
        tx.execute("UPDATE hands SET public_json=?1 WHERE game_id=?2 AND hand_number=?3",
            params![public_json.to_string(), game_id, hand.number]).map_err(|e| e.to_string())?;
        for p in players {
            tx.execute("UPDATE game_players SET final_stack=?1, chip_delta=?1-starting_stack WHERE game_id=?2 AND player_id=?3",
                params![p.stack.0 as i64, game_id, p.id.0 as i64]).map_err(|e| e.to_string())?;
        }
        tx.execute(
            "UPDATE games SET completed_hands=?1 WHERE id=?2",
            params![hand.number, game_id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }
    fn finish_game(&self, game_id: i64, result: &GameResult) -> Result<(), String> {
        let status = if result.stop_reason == StopReason::PlayerLeft { "stopped" } else { "completed" };
        self.connection.execute("UPDATE games SET status=?5,completed_hands=?1,stop_reason=?2,finished_at=?3 WHERE id=?4",
            params![result.completed_hands, format!("{:?}", result.stop_reason), now(), game_id, status]).map_err(|e| e.to_string())?;
        self.connection.execute("UPDATE matches SET status=CASE WHEN EXISTS(SELECT 1 FROM games WHERE match_id=matches.id AND status='failed') THEN 'failed' WHEN EXISTS(SELECT 1 FROM games WHERE match_id=matches.id AND status='stopped') THEN 'stopped' ELSE 'completed' END,finished_at=unixepoch() WHERE id=(SELECT match_id FROM games WHERE id=?1) AND (SELECT COUNT(*) FROM games WHERE match_id=matches.id)=requested_games AND NOT EXISTS(SELECT 1 FROM games WHERE match_id=matches.id AND status IN ('queued','running'))", [game_id]).map_err(|e| e.to_string())?;
        Ok(())
    }
}

pub fn card_code(card: Card) -> String {
    let rank = match card.rank {
        Rank::Two => "2", Rank::Three => "3", Rank::Four => "4", Rank::Five => "5",
        Rank::Six => "6", Rank::Seven => "7", Rank::Eight => "8", Rank::Nine => "9",
        Rank::Ten => "T", Rank::Jack => "J", Rank::Queen => "Q", Rank::King => "K", Rank::Ace => "A",
    };
    let suit = match card.suit { Suit::Clubs => "c", Suit::Diamonds => "d", Suit::Hearts => "h", Suit::Spades => "s" };
    format!("{rank}{suit}")
}

fn street_code(street: Street) -> &'static str {
    match street {
        Street::Preflop => "preflop",
        Street::Flop => "flop",
        Street::Turn => "turn",
        Street::River => "river",
        Street::Showdown => "showdown",
        Street::Complete => "complete",
    }
}

fn public_stacks_json(stacks: &[PublicPlayerStack]) -> Value {
    Value::Array(
        stacks
            .iter()
            .map(|stack| {
                json!({
                    "player_id": stack.player_id.0.to_string(),
                    "seat": stack.seat,
                    "stack": stack.stack.0.to_string(),
                })
            })
            .collect(),
    )
}

pub fn public_action_json(action: &PublicAction) -> Value {
    json!({
        "street": street_code(action.street),
        "player_id": action.player_id.0.to_string(),
        "kind": action.kind.as_str(),
        "total": action.total.0.to_string(),
    })
}

fn public_actions_json(actions: &[PublicAction]) -> Value {
    Value::Array(actions.iter().map(public_action_json).collect())
}

pub fn hand_context_json(hand: &HandContext) -> Value {
    json!({
        "hand_number": hand.hand_number.to_string(),
        "hand_id": hand.hand_id.0.to_string(),
        "button_player_id": hand.button_player_id.0.to_string(),
        "small_blind": hand.small_blind.0.to_string(),
        "big_blind": hand.big_blind.0.to_string(),
        "starting_stacks": public_stacks_json(&hand.starting_stacks),
        "actions": public_actions_json(&hand.actions),
    })
}

pub fn previous_hand_json(hand: &PreviousHandSummary) -> Value {
    json!({
        "hand_number": hand.hand_number.to_string(),
        "hand_id": hand.hand_id.0.to_string(),
        "button_player_id": hand.button_player_id.0.to_string(),
        "small_blind": hand.small_blind.0.to_string(),
        "big_blind": hand.big_blind.0.to_string(),
        "starting_stacks": public_stacks_json(&hand.starting_stacks),
        "board": hand.board.iter().copied().map(card_code).collect::<Vec<_>>(),
        "actions": public_actions_json(&hand.actions),
        "awards": hand.awards.iter().map(|award| json!({
            "amount": award.amount.0.to_string(),
            "winners": award.winners.iter().map(|id| id.0.to_string()).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "final_stacks": public_stacks_json(&hand.final_stacks),
    })
}

pub fn public_hand_json(hand: &HandSummary, players: &[Player]) -> Value {
    let events: Vec<Value> = hand.events.iter().map(|event| match event {
        Event::HandStarted { hand_id, button } => json!({"type":"hand_started","hand_id":hand_id.0.to_string(),"button":button.0.to_string()}),
        Event::BlindPosted { player, amount, big } => json!({"type":"blind_posted","player_id":player.0.to_string(),"amount":amount.0.to_string(),"big":big}),
        Event::CardsDealt { player } => json!({"type":"cards_dealt","player_id":player.0.to_string()}),
        Event::ActionTaken { player, action, paid, .. } => {
            let (kind, total) = match action {
                Action::Fold => ("fold", None), Action::Check => ("check", None), Action::Call => ("call", None),
                Action::Bet { total } => ("bet", Some(total.0.to_string())),
                Action::RaiseTo { total } => ("raise_to", Some(total.0.to_string())), Action::AllIn => ("all_in", None),
            };
            json!({"type":"action","player_id":player.0.to_string(),"action":kind,"total":total,"paid":paid.0.to_string()})
        }
        Event::StreetAdvanced { street } => json!({"type":"street_advanced","street":format!("{street:?}").to_lowercase()}),
        Event::BoardDealt { cards } => json!({"type":"board_dealt","cards":cards.iter().copied().map(card_code).collect::<Vec<_>>()}),
        Event::PlayerFolded { player } => json!({"type":"player_folded","player_id":player.0.to_string()}),
        Event::PlayerAllIn { player } => json!({"type":"player_all_in","player_id":player.0.to_string()}),
        Event::PotAwarded { amount, winners } => json!({"type":"pot_awarded","amount":amount.0.to_string(),"winners":winners.iter().map(|id| id.0.to_string()).collect::<Vec<_>>()}),
        Event::HandCompleted { hand_id } => json!({"type":"hand_completed","hand_id":hand_id.0.to_string()}),
    }).collect();
    json!({
        "hand_number": hand.number,
        "hand_id": hand.id.0.to_string(),
        "uuid": hand.uuid.as_str(),
        "button_player_id": hand.button.0.to_string(),
        "events": events,
        "awards": hand.result.awards.iter().map(|award| json!({"amount":award.amount.0.to_string(),"winners":award.winners.iter().map(|id| id.0.to_string()).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "stacks": players.iter().map(|player| json!({"player_id":player.id.0.to_string(),"stack":player.stack.0.to_string()})).collect::<Vec<_>>(),
        "hole_cards": hand.hole_cards.iter().map(|(player_id, cards)| json!({
            "player_id": player_id.0.to_string(),
            "cards": cards.iter().copied().map(card_code).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}
