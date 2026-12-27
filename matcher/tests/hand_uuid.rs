use std::{
    collections::HashSet,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use matcher::{
    play_game, AgentError, GameConfig, GamePlayer, PlayerAgent, PlayerObservation, SqliteRepository,
};
use poker_core::{Action, Chips, HoldemRules, PlayerId};
use rusqlite::Connection;
use serde_json::{json, Value};
use uuid::Uuid;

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

fn temp_db(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "matcher-hand-uuid-{label}-{}-{}.sqlite",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

fn players() -> Vec<GamePlayer> {
    vec![
        GamePlayer {
            id: PlayerId(101),
            name: "Calling Station A".into(),
            seat: 0,
            agent: Box::new(CheckCallAgent),
        },
        GamePlayer {
            id: PlayerId(102),
            name: "Calling Station B".into(),
            seat: 1,
            agent: Box::new(CheckCallAgent),
        },
    ]
}

fn config(hands: u32, seed: u64) -> GameConfig {
    GameConfig {
        hands,
        initial_stack: Chips(100),
        rules: HoldemRules {
            small_blind: Chips(1),
            big_blind: Chips(2),
        },
        seed,
    }
}

#[test]
fn stores_unique_uuid_for_every_hand_and_matches_public_json() {
    let path = temp_db("unique");
    let store = SqliteRepository::open(&path).unwrap();
    play_game(config(2, 42), players(), &store).unwrap();
    play_game(config(2, 43), players(), &store).unwrap();
    drop(store);

    let connection = Connection::open(&path).unwrap();
    let mut statement = connection
        .prepare("SELECT uuid, public_json FROM hands ORDER BY game_id, hand_number")
        .unwrap();
    let rows = statement
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 4);

    let mut seen = HashSet::new();
    for (uuid, public_json) in rows {
        let parsed = Uuid::parse_str(&uuid).expect("database uuid is valid");
        assert_eq!(parsed.get_version_num(), 4);
        assert!(seen.insert(uuid.clone()), "hand UUIDs must be unique");

        let public: Value = serde_json::from_str(&public_json).unwrap();
        assert_eq!(public["uuid"], json!(uuid));
        let events = public["events"].as_array().unwrap();
        assert!(events.iter().any(|event| event["type"] == "hand_started"));
    }
    assert_eq!(seen.len(), 4);

    drop(statement);
    drop(connection);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn migration_backfills_existing_hand_rows_once() {
    let path = temp_db("migration");
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE hands(game_id INTEGER NOT NULL, hand_number INTEGER NOT NULL,
               core_hand_id INTEGER NOT NULL, button_player_id INTEGER NOT NULL, status TEXT NOT NULL,
               result_debug TEXT NOT NULL, event_log TEXT NOT NULL, PRIMARY KEY(game_id, hand_number));
             INSERT INTO hands(game_id,hand_number,core_hand_id,button_player_id,status,result_debug,event_log)
               VALUES(1,1,1,101,'completed','debug','log'),(1,2,2,101,'completed','debug','log');",
        )
        .unwrap();
    drop(connection);

    let read_uuids = || {
        let connection = Connection::open(&path).unwrap();
        let mut statement = connection
            .prepare("SELECT uuid FROM hands ORDER BY hand_number")
            .unwrap();
        let uuids = statement
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let index: Option<String> = connection
            .query_row(
                "SELECT name FROM sqlite_master WHERE type='index' AND name='hands_uuid_unique'",
                [],
                |row| row.get(0),
            )
            .ok();
        (uuids, index)
    };

    let store = SqliteRepository::open(&path).unwrap();
    drop(store);
    let (first, index) = read_uuids();
    assert_eq!(first.len(), 2);
    assert_eq!(index.as_deref(), Some("hands_uuid_unique"));
    let unique: HashSet<_> = first.iter().cloned().collect();
    assert_eq!(unique.len(), 2);
    assert!(first.iter().all(|uuid| Uuid::parse_str(uuid).is_ok()));

    let store = SqliteRepository::open(&path).unwrap();
    drop(store);
    let (second, _) = read_uuids();
    assert_eq!(first, second);

    let _ = std::fs::remove_file(&path);
}
