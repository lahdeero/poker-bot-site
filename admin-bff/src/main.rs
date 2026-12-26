use axum::{extract::{State, ws::{Message, WebSocket, WebSocketUpgrade}}, response::IntoResponse, routing::get, Router};
use poker_core::{Action, Card, Chips, HoldemRules, PlayerId, Rank, Suit};
use futures_util::StreamExt;
use matcher::{hand_context_json, play_game, previous_hand_json, public_hand_json, AgentError, GameConfig, GamePlayer, HandSummary, MatchRepository, PlayerAgent, PlayerObservation, SqliteRepository, MAX_PREVIOUS_HANDS};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::{hash_map::DefaultHasher, HashSet}, env, hash::{Hash, Hasher}, io::{BufRead, BufReader, Write}, process::{Child, ChildStdin, ChildStderr, ChildStdout, Command, Stdio}, sync::{Arc, atomic::{AtomicU64, Ordering}, mpsc}, thread, time::Duration};
use tokio::sync::broadcast;

const MAX_LIMIT: u32 = 100;
const MAX_RESPONSE_BYTES: usize = 65_536;
const MAX_STDERR_LINE_BYTES: usize = 512;
const MAX_STDERR_LOG_BYTES: usize = 8_192;
const DEFAULT_DECISION_TIMEOUT_MS: u64 = 10_000;
const DEFAULT_STARTUP_TIMEOUT_MS: u64 = 15_000;
const MAX_TIMEOUT_MS: u64 = 3_600_000;
const DEFAULT_PREVIOUS_HANDS: usize = 0;
#[derive(Clone, Deserialize)]
struct BotSpec { id: String, name: String, player_id: u64, program: String, #[serde(default)] args: Vec<String> }
#[derive(Clone, Copy, Debug)]
struct BotRuntimeConfig { decision_timeout: Duration, startup_timeout: Duration, previous_hands: usize }
#[derive(Clone)]
struct AppState { db_path: String, bots: Arc<Vec<BotSpec>>, events: broadcast::Sender<Value>, bot_config: BotRuntimeConfig }

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let db_path = env::var("ADMIN_DB").unwrap_or_else(|_| "poker.sqlite".into());
    let _repository = SqliteRepository::open(&db_path)?;
    backfill_legacy_matches(&db_path)?;
    let bots: Vec<BotSpec> = env::var("ADMIN_BOT_REGISTRY").ok().map(|value| serde_json::from_str(&value)).transpose()?.unwrap_or_default();
    let bot_config = bot_runtime_config_from_env()?;
    let (events, _) = broadcast::channel(256);
    let state = AppState { db_path, bots: Arc::new(bots), events, bot_config };
    let app = Router::new().route("/ws", get(ws_handler)).with_state(state);
    let address = env::var("ADMIN_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let listener = tokio::net::TcpListener::bind(&address).await?;
    eprintln!("admin-bff listening on ws://{address}/ws");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(mut socket: WebSocket, state: AppState) {
    let mut subscribed = HashSet::<String>::new();
    let mut receiver = state.events.subscribe();
    loop {
        tokio::select! {
            message = socket.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    let request: Value = match serde_json::from_str(&text) {
                        Ok(value) => value,
                        Err(_) => { if send(&mut socket, json!({"type":"error","protocol_version":1,"request_id":Value::Null,"error":{"code":"invalid_json","message":"Expected one JSON object."}})).await.is_err() { break; } continue; }
                    };
                    let request_id = request.get("request_id").cloned().unwrap_or(Value::Null);
                    if request.get("protocol_version").and_then(Value::as_u64) != Some(1) {
                        if send(&mut socket, error(request_id, "unsupported_version", "protocol_version must be 1")).await.is_err() { break; }
                        continue;
                    }
                    let kind = request.get("type").and_then(Value::as_str).unwrap_or("");
                    let payload = request.get("payload").cloned().unwrap_or_else(|| json!({}));
                    let result = match kind {
                        "games.list" => list_games(&state.db_path, &payload),
                        "matches.list" => list_matches(&state.db_path, &payload),
                        "matches.get" => get_match(&state.db_path, &payload),
                        "games.get" => get_game(&state.db_path, &payload),
                        "bots.list" => Ok(json!({"bots":state.bots.iter().map(|bot| json!({"id":bot.id,"name":bot.name,"player_id":bot.player_id.to_string(),"bot_type":bot_type(bot)})).collect::<Vec<_>>()})),
                        "games.create" => create_game(&state, &payload),
                        "matches.create" => create_match(&state, &payload),
                        "games.subscribe" => {
                            let id = payload.get("game_id").and_then(Value::as_str).unwrap_or("").to_owned();
                            if id.is_empty() { Err(("invalid_request", "game_id is required".into())) }
                            else { match get_game(&state.db_path, &json!({"game_id":id,"hand_limit":MAX_LIMIT})) { Ok(snapshot) => { subscribed.insert(id); Ok(json!({"snapshot":snapshot})) }, Err(error) => Err(error) } }
                        }
                        "games.unsubscribe" => { if let Some(id) = payload.get("game_id").and_then(Value::as_str) { subscribed.remove(id); } Ok(json!({"unsubscribed":true})) }
                        _ => Err(("unknown_command", "Unsupported command type.".into())),
                    };
                    let response = match result { Ok(body) => json!({"protocol_version":1,"type":"response","request_id":request_id,"body":body}), Err((code,message)) => error(request_id,code,&message) };
                    if send(&mut socket, response).await.is_err() { break; }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {}
            },
            event = receiver.recv() => if let Ok(event) = event {
                let game_id = event.get("game_id").and_then(Value::as_str).unwrap_or("");
                if event.get("type").and_then(Value::as_str) == Some("games.changed") || subscribed.contains(game_id) {
                    if send(&mut socket, event).await.is_err() { break; }
                }
            }
        }
    }
}

fn error(request_id: Value, code: &str, message: &str) -> Value {
    json!({"protocol_version":1,"type":"error","request_id":request_id,"error":{"code":code,"message":message}})
}
async fn send(socket: &mut WebSocket, value: Value) -> Result<(), axum::Error> { socket.send(Message::Text(value.to_string())).await }

fn open(path: &str) -> Result<Connection, ( &'static str, String)> {
    let connection = Connection::open(path).map_err(|_| ("storage_error", "Could not open game storage.".into()))?;
    connection.execute_batch("PRAGMA foreign_keys=ON").map_err(|_| ("storage_error", "Could not read game storage.".into()))?;
    Ok(connection)
}

fn list_games(path: &str, payload: &Value) -> Result<Value, (&'static str, String)> {
    let limit = payload.get("limit").and_then(Value::as_u64).unwrap_or(50).clamp(1, MAX_LIMIT as u64) as u32;
    let offset = payload.get("offset").and_then(Value::as_u64).unwrap_or(0).min(1_000_000);
    let status = payload.get("status").and_then(Value::as_str);
    let connection = open(path)?;
    let mut statement = connection.prepare("SELECT id,status,requested_hands,completed_hands,created_at,finished_at,stop_reason,match_id FROM games WHERE (?1 IS NULL OR status=?1) ORDER BY created_at DESC,id DESC LIMIT ?2 OFFSET ?3").map_err(|_| ("storage_error", "Could not list games.".into()))?;
    let rows = statement.query_map(params![status, limit, offset], |row| Ok(json!({"game_id":row.get::<_,i64>(0)?.to_string(),"status":row.get::<_,String>(1)?,"requested_hands":row.get::<_,u32>(2)?,"completed_hands":row.get::<_,u32>(3)?,"created_at":row.get::<_,i64>(4)?,"finished_at":row.get::<_,Option<i64>>(5)?,"stop_reason":row.get::<_,Option<String>>(6)?,"match_id":row.get::<_,Option<i64>>(7)?.map(|value|value.to_string())}))).map_err(|_| ("storage_error", "Could not list games.".into()))?;
    let mut games = Vec::new(); for row in rows { games.push(row.map_err(|_| ("storage_error", "Could not list games.".into()))?); }
    let next_offset=if games.len()==limit as usize {Some(offset+u64::from(limit))}else{None};
    Ok(json!({"games":games,"limit":limit,"next_offset":next_offset}))
}

fn game_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({"game_id":row.get::<_,i64>(0)?.to_string(),"status":row.get::<_,String>(1)?,"requested_hands":row.get::<_,u32>(2)?,"completed_hands":row.get::<_,u32>(3)?,"created_at":row.get::<_,i64>(4)?,"finished_at":row.get::<_,Option<i64>>(5)?,"stop_reason":row.get::<_,Option<String>>(6)?,"match_id":row.get::<_,Option<i64>>(7)?.map(|value|value.to_string())}))
}

fn backfill_legacy_matches(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut connection = Connection::open(path)?;
    connection.execute_batch("PRAGMA foreign_keys=ON")?;
    let tx = connection.transaction()?;
    let legacy = {
        let mut statement = tx.prepare("SELECT id,status,created_at,finished_at FROM games WHERE match_id IS NULL ORDER BY id ASC")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_,i64>(0)?, row.get::<_,String>(1)?, row.get::<_,i64>(2)?, row.get::<_,Option<i64>>(3)?)))?;
        let mut entries = Vec::new();
        for row in rows { entries.push(row?); }
        entries
    };
    for (game_id, game_status, created_at, finished_at) in legacy {
        let status = match game_status.as_str() { "completed" | "failed" | "stopped" => game_status.as_str(), _ => "running" };
        tx.execute("INSERT INTO matches(status,requested_games,created_at,finished_at) VALUES(?1,1,?2,?3)", params![status, created_at, finished_at])?;
        let match_id = tx.last_insert_rowid();
        tx.execute("UPDATE games SET match_id=?1 WHERE id=?2", params![match_id, game_id])?;
    }
    tx.commit()?;
    Ok(())
}

fn list_matches(path: &str, payload: &Value) -> Result<Value, (&'static str, String)> {
    let limit = payload.get("limit").and_then(Value::as_u64).unwrap_or(50).clamp(1, MAX_LIMIT as u64) as u32;
    let offset = payload.get("offset").and_then(Value::as_u64).unwrap_or(0).min(1_000_000);
    let status = payload.get("status").and_then(Value::as_str);
    let connection = open(path)?;
    let entries = {
        let mut statement = connection.prepare("SELECT id,status,requested_games,created_at,finished_at FROM matches WHERE (?1 IS NULL OR status=?1) ORDER BY created_at DESC,id DESC LIMIT ?2 OFFSET ?3").map_err(|_| ("storage_error","Could not list matches.".into()))?;
        let rows = statement.query_map(params![status, limit, offset], |row| Ok((row.get::<_,i64>(0)?, row.get::<_,String>(1)?, row.get::<_,i64>(2)?, row.get::<_,i64>(3)?, row.get::<_,Option<i64>>(4)?))).map_err(|_| ("storage_error","Could not list matches.".into()))?;
        let mut entries = Vec::new();
        for row in rows { entries.push(row.map_err(|_| ("storage_error","Could not list matches.".into()))?); }
        entries
    };
    let mut matches = Vec::new();
    for (id, status, requested_games, created_at, finished_at) in entries {
        let games = match_games(&connection, id, "Could not list matches.")?;
        matches.push(json!({"match_id":id.to_string(),"status":status,"requested_games":requested_games,"created_at":created_at,"finished_at":finished_at,"games":games}));
    }
    let next_offset = if matches.len() == limit as usize { Some(offset + u64::from(limit)) } else { None };
    Ok(json!({"matches":matches,"limit":limit,"next_offset":next_offset}))
}

fn get_match(path: &str, payload: &Value) -> Result<Value, (&'static str, String)> {
    let id = payload.get("match_id").and_then(Value::as_str).and_then(|id| id.parse::<i64>().ok()).ok_or(("invalid_request","match_id must be a decimal string".into()))?;
    let connection = open(path)?;
    let (status, requested_games, created_at, finished_at) = connection.query_row("SELECT status,requested_games,created_at,finished_at FROM matches WHERE id=?1", [id], |row| Ok((row.get::<_,String>(0)?, row.get::<_,i64>(1)?, row.get::<_,i64>(2)?, row.get::<_,Option<i64>>(3)?))).optional().map_err(|_| ("storage_error","Could not read match.".into()))?.ok_or(("not_found","Match not found.".into()))?;
    let games = match_games(&connection, id, "Could not read match games.")?;
    Ok(json!({"match":{"match_id":id.to_string(),"status":status,"requested_games":requested_games,"created_at":created_at,"finished_at":finished_at,"games":games}}))
}

fn match_games(connection: &Connection, match_id: i64, message: &'static str) -> Result<Vec<Value>, (&'static str, String)> {
    let mut games = {
        let mut statement = connection.prepare("SELECT id,status,requested_hands,completed_hands,created_at,finished_at,stop_reason,match_id FROM games WHERE match_id=?1 ORDER BY id ASC").map_err(|_| ("storage_error", message.into()))?;
        let rows = statement.query_map([match_id], game_row).map_err(|_| ("storage_error", message.into()))?;
        let mut games = Vec::new();
        for row in rows { games.push(row.map_err(|_| ("storage_error", message.into()))?); }
        games
    };
    for game in &mut games {
        let game_id = game.get("game_id").and_then(Value::as_str).and_then(|value| value.parse::<i64>().ok()).unwrap_or_default();
        let status = game.get("status").and_then(Value::as_str).unwrap_or("");
        game["winners"] = Value::Array(game_winners(connection, game_id, status, message)?);
    }
    Ok(games)
}

fn game_winners(connection: &Connection, game_id: i64, status: &str, message: &'static str) -> Result<Vec<Value>, (&'static str, String)> {
    if status != "completed" && status != "stopped" { return Ok(Vec::new()); }
    let mut statement = connection.prepare("SELECT gp.player_id,p.name FROM game_players gp JOIN players p ON p.id=gp.player_id WHERE gp.game_id=?1 AND gp.final_stack IS NOT NULL AND gp.final_stack=(SELECT MAX(final_stack) FROM game_players WHERE game_id=?1) ORDER BY gp.seat ASC").map_err(|_| ("storage_error", message.into()))?;
    let rows = statement.query_map([game_id], |row| Ok(json!({"player_id":row.get::<_,i64>(0)?.to_string(),"name":row.get::<_,String>(1)?}))).map_err(|_| ("storage_error", message.into()))?;
    let mut winners = Vec::new();
    for row in rows { winners.push(row.map_err(|_| ("storage_error", message.into()))?); }
    Ok(winners)
}

fn get_game(path: &str, payload: &Value) -> Result<Value, (&'static str, String)> {
    let id = payload.get("game_id").and_then(Value::as_str).and_then(|id| id.parse::<i64>().ok()).ok_or(("invalid_request","game_id must be a decimal string".into()))?;
    let limit = payload.get("hand_limit").and_then(Value::as_u64).unwrap_or(50).clamp(1, MAX_LIMIT as u64) as u32;
    let connection = open(path)?;
    let game = connection.query_row("SELECT id,status,variant,requested_hands,completed_hands,small_blind,big_blind,initial_stack,seed,stop_reason,created_at,finished_at,failure_message,match_id FROM games WHERE id=?1",[id],|row|{let stored_reason=row.get::<_,Option<String>>(9)?;let stop_reason=stored_reason.map(|value|match value.as_str(){"RequestedHandsComplete"=>"requested_hands_complete","FewerThanTwoPlayersWithChips"=>"fewer_than_two_players_with_chips",_=>"other"});Ok(json!({"game_id":row.get::<_,i64>(0)?.to_string(),"status":row.get::<_,String>(1)?,"variant":row.get::<_,String>(2)?,"requested_hands":row.get::<_,u32>(3)?,"completed_hands":row.get::<_,u32>(4)?,"small_blind":row.get::<_,i64>(5)?.to_string(),"big_blind":row.get::<_,i64>(6)?.to_string(),"initial_stack":row.get::<_,i64>(7)?.to_string(),"seed":row.get::<_,i64>(8)?.to_string(),"stop_reason":stop_reason,"created_at":row.get::<_,i64>(10)?,"finished_at":row.get::<_,Option<i64>>(11)?,"failure":row.get::<_,Option<String>>(12)?,"match_id":row.get::<_,Option<i64>>(13)?.map(|value|value.to_string())}))}).optional().map_err(|_| ("storage_error","Could not read game.".into()))?.ok_or(("not_found","Game not found.".into()))?;
    let mut participants_statement = connection.prepare("SELECT player_id,name,seat,starting_stack,final_stack,chip_delta FROM game_players JOIN players ON players.id=game_players.player_id WHERE game_id=?1 ORDER BY seat").map_err(|_| ("storage_error","Could not read participants.".into()))?;
    let participants_iter = participants_statement.query_map([id], |row|Ok(json!({"player_id":row.get::<_,i64>(0)?.to_string(),"name":row.get::<_,String>(1)?,"seat":row.get::<_,u16>(2)?,"starting_stack":row.get::<_,i64>(3)?.to_string(),"final_stack":row.get::<_,Option<i64>>(4)?.map(|value|value.to_string()),"chip_delta":row.get::<_,Option<i64>>(5)?.map(|value|value.to_string())}))).map_err(|_| ("storage_error","Could not read participants.".into()))?;
    let mut participants = Vec::new(); for row in participants_iter { participants.push(row.map_err(|_| ("storage_error","Could not read participants.".into()))?); }
    let mut hands_statement = connection.prepare("SELECT public_json FROM hands WHERE game_id=?1 ORDER BY hand_number DESC LIMIT ?2").map_err(|_| ("storage_error","Could not read hands.".into()))?;
    let hand_iter = hands_statement.query_map(params![id,limit], |row| row.get::<_,Option<String>>(0)).map_err(|_| ("storage_error","Could not read hands.".into()))?;
    let mut hands = Vec::new(); for row in hand_iter { if let Some(data) = row.map_err(|_| ("storage_error","Could not read hands.".into()))? { if let Ok(value)=serde_json::from_str::<Value>(&data) { hands.push(value); } } }
    hands.reverse();
    Ok(json!({"game":game,"participants":participants,"hands":hands,"partial":game["status"]=="running" || game["status"]=="queued"}))
}

fn create_game(state: &AppState, payload: &Value) -> Result<Value, (&'static str, String)> {
    let ids = payload.get("bot_ids").and_then(Value::as_array).ok_or(("invalid_request","bot_ids must be an array".into()))?;
    if ids.len() < 2 { return Err(("invalid_request","At least two bots are required.".into())); }
    if ids.len() > u16::MAX as usize + 1 { return Err(("invalid_request","Too many bots for the supported seat range.".into())); }
    let mut selected = Vec::new(); let mut unique = HashSet::new();
    for id in ids {
        let id = id.as_str().ok_or(("invalid_request","Bot IDs must be strings.".into()))?;
        if !unique.insert(id) { return Err(("invalid_request","Bot IDs must be unique.".into())); }
        selected.push(state.bots.iter().find(|bot| bot.id == id).cloned().ok_or(("unknown_bot",format!("Bot '{id}' is not registered.")))?);
    }
    let hands = payload.get("hands").and_then(Value::as_u64).filter(|n| *n>0 && *n<=100_000).ok_or(("invalid_request","hands must be between 1 and 100000.".into()))? as u32;
    let initial = decimal(payload,"initial_stack")?;
    let small = decimal(payload,"small_blind")?; let big = decimal(payload,"big_blind")?;
    if initial==0 || small==0 || big<small { return Err(("invalid_request","Stack and blinds must be positive, and big blind must be at least the small blind.".into())); }
    let seed = payload.get("seed").and_then(Value::as_str).map(str::parse::<u64>).transpose().map_err(|_| ("invalid_request","seed must be an unsigned decimal string.".into()))?.unwrap_or_else(|| (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64).max(1));
    if initial>i64::MAX as u64 || small>i64::MAX as u64 || big>i64::MAX as u64 || seed>i64::MAX as u64 || selected.iter().any(|bot|bot.player_id>i64::MAX as u64) { return Err(("invalid_request","IDs, seed, blinds, and stack must fit SQLite's signed 64-bit storage.".into())); }
    let duplicate_player_id = selected.iter().map(|bot|bot.player_id).collect::<HashSet<_>>().len()!=selected.len();
    if duplicate_player_id { return Err(("invalid_registry","Registered bot player IDs must be unique.".into())); }
    let config=GameConfig{hands,initial_stack:Chips(initial),rules:HoldemRules{small_blind:Chips(small),big_blind:Chips(big)},seed};
    let match_id = match payload.get("match_id").and_then(Value::as_str) {
        Some(raw) => raw.parse::<i64>().map_err(|_| ("invalid_request","match_id must be a decimal string.".into()))?,
        None => create_single_game_match(&state.db_path)?,
    };
    let reservation = reserve_game(&state.db_path, &config, &selected, match_id)?;
    let game_id = reservation.to_string();
    let id_cell=Arc::new(AtomicU64::new(reservation as u64));
    let events=state.events.clone();
    let bot_config = state.bot_config;
    let players=selected.into_iter().enumerate().map(|(seat,bot)| GamePlayer{id:PlayerId(bot.player_id),name:bot.name.clone(),seat:seat as u16,agent:Box::new(ProcessAgent::new(bot,id_cell.clone(),events.clone(),bot_config))}).collect::<Vec<_>>();
    let db=state.db_path.clone();
    let worker_game_id=game_id.clone();
    std::thread::spawn(move || {
        let game_id=worker_game_id;
        let repository = match SqliteRepository::open(&db) { Ok(repo)=>repo, Err(error)=>{ eprintln!("admin-bff: cannot open matcher store for game {reservation}: {error}"); if let Ok(connection)=Connection::open(&db) { let _=connection.execute("UPDATE games SET status='failed',finished_at=unixepoch(),failure_message='Game storage could not be opened.' WHERE id=?1",[reservation]); let _=connection.execute("UPDATE matches SET status='failed',finished_at=unixepoch() WHERE id=(SELECT match_id FROM games WHERE id=?1) AND (SELECT COUNT(*) FROM games WHERE match_id=matches.id)=requested_games AND NOT EXISTS(SELECT 1 FROM games WHERE match_id=matches.id AND status IN ('queued','running'))",[reservation]); } let _=events.send(json!({"protocol_version":1,"type":"game.updated","game_id":game_id,"status":"failed","failure":"Game storage could not be opened."})); let _=events.send(json!({"protocol_version":1,"type":"games.changed","game_id":game_id})); return; } };
        let observer=BroadcastRepository{inner:repository,events:events.clone(),game_id:reservation,db_path:db.clone()};
        let result=play_game(config,players,&observer);
        if let Err(error)=result {
            eprintln!("admin-bff: game {reservation} failed: {error}");
            let failure="Game execution failed. Check the BFF server log for details.";
            if let Ok(connection)=Connection::open(&db) { let _=connection.execute("UPDATE games SET status='failed',finished_at=unixepoch(),failure_message=?1 WHERE id=?2",params![failure,reservation]); let _=connection.execute("UPDATE matches SET status='failed',finished_at=unixepoch() WHERE id=(SELECT match_id FROM games WHERE id=?1) AND (SELECT COUNT(*) FROM games WHERE match_id=matches.id)=requested_games AND NOT EXISTS(SELECT 1 FROM games WHERE match_id=matches.id AND status IN ('queued','running'))",[reservation]); }
            let _=events.send(json!({"protocol_version":1,"type":"game.updated","game_id":game_id,"status":"failed","failure":failure}));
            let _=events.send(json!({"protocol_version":1,"type":"games.changed","game_id":game_id}));
        }
    });
    let _=state.events.send(json!({"protocol_version":1,"type":"games.changed","game_id":game_id}));
    Ok(json!({"accepted":true,"game_id":game_id,"status":"queued"}))
}

fn create_single_game_match(path: &str) -> Result<i64, (&'static str, String)> {
    let connection = open(path)?;
    connection.execute("INSERT INTO matches(status,requested_games,created_at) VALUES('running',1,unixepoch())", [])
        .map_err(|_| ("storage_error", "Could not create match.".into()))?;
    Ok(connection.last_insert_rowid())
}

fn create_match(state: &AppState, payload: &Value) -> Result<Value, (&'static str, String)> {
    let count = payload.get("games").and_then(Value::as_u64).filter(|n| *n > 0 && *n <= 100)
        .ok_or(("invalid_request", "games must be between 1 and 100.".into()))?;
    let _repository = SqliteRepository::open(&state.db_path).map_err(|_| ("storage_error", "Could not initialize game storage.".into()))?;
    let connection = open(&state.db_path)?;
    connection.execute("INSERT INTO matches(status,requested_games,created_at) VALUES('running',?1,unixepoch())", [count])
        .map_err(|_| ("storage_error", "Could not create match.".into()))?;
    let match_id = connection.last_insert_rowid().to_string();
    let mut game_ids = Vec::with_capacity(count as usize);
    for index in 0..count {
        let mut game_payload = payload.clone();
        game_payload.as_object_mut().expect("payload is an object").remove("games");
        game_payload["match_id"] = json!(match_id);
        if let Some(seed) = payload.get("seed").and_then(Value::as_str).and_then(|value| value.parse::<u64>().ok()) {
            let next = seed.checked_add(index).filter(|value| *value <= i64::MAX as u64)
                .ok_or(("invalid_request", "Seed is too large for the selected number of games.".into()))?;
            game_payload["seed"] = json!(next.to_string());
        }
        let result = create_game(state, &game_payload)?;
        game_ids.push(result["game_id"].clone());
    }
    Ok(json!({"accepted":true,"match_id":match_id,"game_ids":game_ids,"status":"queued"}))
}
fn decimal(payload:&Value,key:&str)->Result<u64,(&'static str,String)>{ payload.get(key).and_then(Value::as_str).and_then(|value|value.parse().ok()).ok_or(("invalid_request",format!("{key} must be an unsigned decimal string."))) }

fn bot_type(bot:&BotSpec)->String{let mut hasher=DefaultHasher::new();bot.program.hash(&mut hasher);bot.args.hash(&mut hasher);format!("type-{:016x}",hasher.finish())}

fn reserve_game(path:&str,config:&GameConfig,players:&[BotSpec],match_id:i64)->Result<i64,(&'static str,String)>{
    let _repository=SqliteRepository::open(path).map_err(|_|("storage_error","Could not initialize game storage.".into()))?;
    let mut connection=open(path)?;
    let tx=connection.transaction().map_err(|_|("storage_error","Could not reserve game.".into()))?;
    tx.execute("INSERT INTO games(status,variant,requested_hands,small_blind,big_blind,initial_stack,seed,created_at,match_id) VALUES('queued','texas_holdem',?1,?2,?3,?4,?5,unixepoch(),?6)",params![config.hands,config.rules.small_blind.0 as i64,config.rules.big_blind.0 as i64,config.initial_stack.0 as i64,config.seed as i64,match_id]).map_err(|_|("storage_error","Could not reserve game.".into()))?;
    let id=tx.last_insert_rowid();
    for (seat,player) in players.iter().enumerate(){tx.execute("INSERT INTO players(id,name,created_at) VALUES(?1,?2,unixepoch()) ON CONFLICT(id) DO UPDATE SET name=excluded.name",params![player.player_id as i64,player.name]).map_err(|_|("storage_error","Could not register game players.".into()))?;tx.execute("INSERT INTO game_players(game_id,player_id,seat,starting_stack) VALUES(?1,?2,?3,?4)",params![id,player.player_id as i64,seat as u16,config.initial_stack.0 as i64]).map_err(|_|("storage_error","Could not register game players.".into()))?;}
    tx.commit().map_err(|_|("storage_error","Could not reserve game.".into()))?;
    Ok(id)
}

struct BroadcastRepository { inner: SqliteRepository, events: broadcast::Sender<Value>, game_id: i64, db_path:String }
impl MatchRepository for BroadcastRepository {
    fn begin_game(&self,_config:&GameConfig,_players:&[GamePlayer])->Result<i64,String>{let connection=Connection::open(&self.db_path).map_err(|e|e.to_string())?;connection.execute("UPDATE games SET status='running' WHERE id=?1",[self.game_id]).map_err(|e|e.to_string())?;let id=self.game_id.to_string();let _=self.events.send(json!({"protocol_version":1,"type":"game.updated","game_id":id,"status":"running","completed_hands":0}));Ok(self.game_id)}
    fn record_hand(&self,game_id:i64,hand:&HandSummary,players:&[poker_core::Player])->Result<(),String>{self.inner.record_hand(game_id,hand,players)?;let mut summary=public_hand_json(hand,players);summary["protocol_version"]=json!(1);summary["type"]=json!("hand.completed");summary["game_id"]=json!(game_id.to_string());let _=self.events.send(summary);let _=self.events.send(json!({"protocol_version":1,"type":"game.updated","game_id":game_id.to_string(),"status":"running","completed_hands":hand.number}));Ok(())}
    fn finish_game(&self,game_id:i64,result:&matcher::GameResult)->Result<(),String>{self.inner.finish_game(game_id,result)?;let _=self.events.send(json!({"protocol_version":1,"type":"game.updated","game_id":game_id.to_string(),"status":"completed","completed_hands":result.completed_hands}));let _=self.events.send(json!({"protocol_version":1,"type":"games.changed","game_id":game_id.to_string()}));Ok(())}
}

fn bot_runtime_config_from_env() -> Result<BotRuntimeConfig, Box<dyn std::error::Error>> {
    let decision_timeout_ms = env_u64("ADMIN_BOT_DECISION_TIMEOUT_MS", DEFAULT_DECISION_TIMEOUT_MS, 1, MAX_TIMEOUT_MS)?;
    let startup_timeout_ms = env_u64("ADMIN_BOT_STARTUP_TIMEOUT_MS", DEFAULT_STARTUP_TIMEOUT_MS, 1, MAX_TIMEOUT_MS)?;
    let previous_hands_raw = env_u64("ADMIN_BOT_PREVIOUS_HANDS", DEFAULT_PREVIOUS_HANDS as u64, 0, MAX_PREVIOUS_HANDS as u64)?;
    Ok(BotRuntimeConfig {
        decision_timeout: Duration::from_millis(decision_timeout_ms),
        startup_timeout: Duration::from_millis(startup_timeout_ms),
        previous_hands: previous_hands_raw as usize,
    })
}

fn env_u64(name: &str, default: u64, min: u64, max: u64) -> Result<u64, Box<dyn std::error::Error>> {
    match env::var(name) {
        Ok(raw) => parse_bounded_config_value(name, Some(&raw), default, min, max),
        Err(env::VarError::NotPresent) => parse_bounded_config_value(name, None, default, min, max),
        Err(env::VarError::NotUnicode(_)) => Err(format!("{name} must be valid UTF-8").into()),
    }
}

fn parse_bounded_config_value(name: &str, raw: Option<&str>, default: u64, min: u64, max: u64) -> Result<u64, Box<dyn std::error::Error>> {
    let Some(raw) = raw else {
        return Ok(default);
    };
    let value: u64 = raw.parse().map_err(|_| format!("{name} must be an unsigned decimal integer"))?;
    if value < min || value > max {
        return Err(format!("{name} must be between {min} and {max}").into());
    }
    Ok(value)
}

enum BotOutput {
    Line(String),
    Eof,
    ReadError(String),
}

enum BoundedLine {
    Line(Vec<u8>),
    TooLong,
    Eof,
}

fn read_line_limited<R: BufRead>(reader: &mut R, limit: usize) -> std::io::Result<BoundedLine> {
    let mut line = Vec::new();
    let mut too_long = false;
    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            if line.is_empty() && !too_long {
                return Ok(BoundedLine::Eof);
            }
            return Ok(if too_long { BoundedLine::TooLong } else { BoundedLine::Line(line) });
        }
        let newline = buffer.iter().position(|byte| *byte == b'\n');
        let chunk_len = newline.map(|index| index + 1).unwrap_or(buffer.len());
        if !too_long {
            if line.len().saturating_add(chunk_len) > limit {
                too_long = true;
            } else {
                line.extend_from_slice(&buffer[..chunk_len]);
            }
        }
        reader.consume(chunk_len);
        if newline.is_some() {
            return Ok(if too_long { BoundedLine::TooLong } else { BoundedLine::Line(line) });
        }
    }
}

fn sanitize_diagnostic(raw: &str) -> String {
    let mut output = String::new();
    for character in raw.trim_end_matches(['\r', '\n']).chars() {
        let character = if character.is_control() { ' ' } else { character };
        if character == ' ' && output.ends_with(' ') {
            continue;
        }
        output.push(character);
        if output.len() >= MAX_STDERR_LINE_BYTES {
            output.push_str("...");
            break;
        }
    }
    output.trim().to_string()
}

fn spawn_stdout_reader(stdout: ChildStdout) -> mpsc::Receiver<BotOutput> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            match read_line_limited(&mut reader, MAX_RESPONSE_BYTES) {
                Ok(BoundedLine::Line(bytes)) => match String::from_utf8(bytes) {
                    Ok(line) => {
                        if sender.send(BotOutput::Line(line)).is_err() {
                            break;
                        }
                    }
                    Err(_) => {
                        let _ = sender.send(BotOutput::ReadError("bot response was not valid UTF-8".into()));
                        break;
                    }
                },
                Ok(BoundedLine::TooLong) => {
                    let _ = sender.send(BotOutput::ReadError(format!("bot response exceeded {MAX_RESPONSE_BYTES} bytes")));
                    break;
                }
                Ok(BoundedLine::Eof) => {
                    let _ = sender.send(BotOutput::Eof);
                    break;
                }
                Err(error) => {
                    let _ = sender.send(BotOutput::ReadError(format!("bot response read failed: {error}")));
                    break;
                }
            }
        }
    });
    receiver
}

fn spawn_stderr_reader(stderr: ChildStderr, bot_id: String) {
    thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut logged_bytes = 0usize;
        loop {
            match read_line_limited(&mut reader, 4_096) {
                Ok(BoundedLine::Line(bytes)) => {
                    if logged_bytes < MAX_STDERR_LOG_BYTES {
                        let raw = String::from_utf8_lossy(&bytes);
                        let sanitized = sanitize_diagnostic(&raw);
                        if !sanitized.is_empty() {
                            eprintln!("admin-bff: bot {bot_id} stderr: {sanitized}");
                            logged_bytes += sanitized.len();
                        }
                    }
                }
                Ok(BoundedLine::TooLong) => {
                    if logged_bytes < MAX_STDERR_LOG_BYTES {
                        eprintln!("admin-bff: bot {bot_id} stderr: (line truncated)");
                        logged_bytes += 16;
                    }
                }
                Ok(BoundedLine::Eof) | Err(_) => break,
            }
        }
    });
}

fn decision_budget(turn: u64, config: BotRuntimeConfig) -> Duration {
    if turn == 1 {
        config.startup_timeout
    } else {
        config.decision_timeout
    }
}

fn decision_request_json(observation: &PlayerObservation, request_id: &str, game_id: &str, previous_hands_limit: usize) -> Value {
    let legal = &observation.legal_actions;
    let players = observation.view.players.iter().map(|player| json!({
        "id": player.id.0.to_string(),
        "seat": player.seat,
        "stack": player.stack.0.to_string(),
        "street_contribution": player.street_contribution.0.to_string(),
        "total_contribution": player.total_contribution.0.to_string(),
        "folded": player.folded,
        "all_in": player.all_in,
        "hole_cards": player.hole_cards.map(|cards| cards.iter().copied().map(card_code).collect::<Vec<_>>())
    })).collect::<Vec<_>>();
    let mut request = json!({
        "protocol_version": 1,
        "type": "decision_request",
        "request_id": request_id,
        "game_id": game_id,
        "hand_id": observation.view.hand_id.0.to_string(),
        "player_id": observation.player_id.0.to_string(),
        "hand": hand_context_json(&observation.hand),
        "observation": {
            "street": format!("{:?}", observation.view.street).to_lowercase(),
            "board": observation.view.board.iter().copied().map(card_code).collect::<Vec<_>>(),
            "pot": observation.view.pot.0.to_string(),
            "actor": observation.view.actor.map(|id| id.0.to_string()),
            "players": players,
            "legal_actions": {
                "to_call": legal.to_call.0.to_string(),
                "can_fold": legal.can_fold,
                "can_check": legal.can_check,
                "can_call": legal.can_call,
                "min_raise_to": legal.min_raise_to.map(|value| value.0.to_string()),
                "max_raise_to": legal.max_raise_to.map(|value| value.0.to_string())
            }
        }
    });
    if previous_hands_limit > 0 {
        let start = observation.previous_hands.len().saturating_sub(previous_hands_limit);
        let previous = observation.previous_hands[start..].iter().map(previous_hand_json).collect::<Vec<_>>();
        request["previous_hands"] = json!(previous);
    }
    request
}

fn parse_decision_response(response: &Value, request_id: &str) -> Result<Action, AgentError> {
    if response.get("protocol_version").and_then(Value::as_u64) != Some(1)
        || response.get("type").and_then(Value::as_str) != Some("decision")
        || response.get("request_id").and_then(Value::as_str) != Some(request_id)
    {
        return Err(AgentError("bot response envelope mismatch".into()));
    }
    let action = response.get("action").ok_or_else(|| AgentError("missing action".into()))?;
    let kind = action.get("kind").and_then(Value::as_str).ok_or_else(|| AgentError("missing action kind".into()))?;
    let total = || action.get("total").and_then(Value::as_str).and_then(|value| value.parse::<u64>().ok()).map(Chips).ok_or_else(|| AgentError("action total must be a decimal string".into()));
    match kind {
        "fold" => Ok(Action::Fold),
        "check" => Ok(Action::Check),
        "call" => Ok(Action::Call),
        "all_in" => Ok(Action::AllIn),
        "bet" => Ok(Action::Bet { total: total()? }),
        "raise_to" => Ok(Action::RaiseTo { total: total()? }),
        _ => Err(AgentError("unknown action kind".into())),
    }
}

struct ProcessAgent {
    spec: BotSpec,
    config: BotRuntimeConfig,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout_rx: Option<mpsc::Receiver<BotOutput>>,
    turn: u64,
    game_id: Arc<AtomicU64>,
    events: broadcast::Sender<Value>,
}

impl ProcessAgent {
    fn new(spec: BotSpec, game_id: Arc<AtomicU64>, events: broadcast::Sender<Value>, config: BotRuntimeConfig) -> Self {
        Self { spec, config, child: None, stdin: None, stdout_rx: None, turn: 0, game_id, events }
    }

    fn start(&mut self) -> Result<(), AgentError> {
        if self.child.is_some() {
            return Ok(());
        }
        let mut child = Command::new(&self.spec.program)
            .args(&self.spec.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| AgentError(format!("could not launch registered bot {:?}: {}", self.spec.id, sanitize_diagnostic(&error.to_string()))))?;
        let stdin = match child.stdin.take() {
            Some(stdin) => stdin,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AgentError("bot stdin unavailable".into()));
            }
        };
        let stdout = match child.stdout.take() {
            Some(stdout) => stdout,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AgentError("bot stdout unavailable".into()));
            }
        };
        let stderr = child.stderr.take();
        self.stdin = Some(stdin);
        self.stdout_rx = Some(spawn_stdout_reader(stdout));
        self.child = Some(child);
        if let Some(stderr) = stderr {
            spawn_stderr_reader(stderr, self.spec.id.clone());
        }
        Ok(())
    }

    fn terminate(&mut self) {
        self.stdin.take();
        self.stdout_rx.take();
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn write_request(&mut self, request: &Value) -> Result<(), AgentError> {
        let input = self.stdin.as_mut().ok_or_else(|| AgentError("bot stdin unavailable".into()))?;
        serde_json::to_writer(&mut *input, request).map_err(|error| AgentError(error.to_string()))?;
        input.write_all(b"\n").and_then(|_| input.flush()).map_err(|error| AgentError(format!("bot request failed: {error}")))
    }
}

impl Drop for ProcessAgent {
    fn drop(&mut self) {
        self.terminate();
    }
}

impl PlayerAgent for ProcessAgent {
    fn choose_action(&mut self, observation: &PlayerObservation) -> Result<Action, AgentError> {
        self.start()?;
        self.turn += 1;
        let game_id = self.game_id.load(Ordering::Relaxed).to_string();
        let request_id = format!("game-{game_id}-hand-{}-turn-{}", observation.view.hand_id.0, self.turn);
        let request = decision_request_json(observation, &request_id, &game_id, self.config.previous_hands);
        if let Err(error) = self.write_request(&request) {
            self.terminate();
            return Err(error);
        }
        let timeout = decision_budget(self.turn, self.config);
        let output = {
            let receiver = self.stdout_rx.as_ref().ok_or_else(|| AgentError("bot stdout unavailable".into()))?;
            receiver.recv_timeout(timeout)
        };
        let line = match output {
            Ok(BotOutput::Line(line)) => line,
            Ok(BotOutput::Eof) => {
                let status = self.child.as_mut().and_then(|child| child.try_wait().ok()).flatten();
                self.terminate();
                return Err(AgentError(match status {
                    Some(status) => format!("bot process exited before responding ({status})"),
                    None => "bot process closed stdout before responding".into(),
                }));
            }
            Ok(BotOutput::ReadError(error)) => {
                self.terminate();
                return Err(AgentError(error));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.terminate();
                let deadline = if self.turn == 1 { "startup" } else { "decision" };
                return Err(AgentError(format!("bot {} exceeded {} ms {deadline} deadline", self.spec.id, timeout.as_millis())));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.terminate();
                return Err(AgentError("bot output reader stopped before responding".into()));
            }
        };
        let response: Value = match serde_json::from_str(&line) {
            Ok(response) => response,
            Err(error) => {
                self.terminate();
                return Err(AgentError(format!("invalid bot JSON: {error}")));
            }
        };
        let chosen = match parse_decision_response(&response, &request_id) {
            Ok(chosen) => chosen,
            Err(error) => {
                self.terminate();
                return Err(error);
            }
        };
        let action_json = match chosen {
            Action::Fold => json!({"kind": "fold"}),
            Action::Check => json!({"kind": "check"}),
            Action::Call => json!({"kind": "call"}),
            Action::AllIn => json!({"kind": "all_in"}),
            Action::Bet { total } => json!({"kind": "bet", "total": total.0.to_string()}),
            Action::RaiseTo { total } => json!({"kind": "raise_to", "total": total.0.to_string()}),
        };
        let _ = self.events.send(json!({
            "protocol_version": 1,
            "type": "game.updated",
            "game_id": game_id,
            "status": "running",
            "hand_id": observation.view.hand_id.0.to_string(),
            "actor_player_id": observation.player_id.0.to_string(),
            "action": action_json,
            "public_state": {
                "street": format!("{:?}", observation.view.street).to_lowercase(),
                "board": observation.view.board.iter().copied().map(card_code).collect::<Vec<_>>(),
                "pot": observation.view.pot.0.to_string(),
                "players": observation.view.players.iter().map(|player| json!({
                    "player_id": player.id.0.to_string(),
                    "seat": player.seat,
                    "stack": player.stack.0.to_string(),
                    "street_contribution": player.street_contribution.0.to_string(),
                    "total_contribution": player.total_contribution.0.to_string(),
                    "folded": player.folded,
                    "all_in": player.all_in
                })).collect::<Vec<_>>()
            }
        }));
        let _ = self.events.send(json!({"protocol_version": 1, "type": "games.changed", "game_id": game_id}));
        Ok(chosen)
    }
}
fn card_code(card:Card)->String{let rank=match card.rank{Rank::Two=>"2",Rank::Three=>"3",Rank::Four=>"4",Rank::Five=>"5",Rank::Six=>"6",Rank::Seven=>"7",Rank::Eight=>"8",Rank::Nine=>"9",Rank::Ten=>"T",Rank::Jack=>"J",Rank::Queen=>"Q",Rank::King=>"K",Rank::Ace=>"A"};let suit=match card.suit{Suit::Clubs=>"c",Suit::Diamonds=>"d",Suit::Hearts=>"h",Suit::Spades=>"s"};format!("{rank}{suit}")}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_game_rows_include_winners_only_when_decided() {
        let path = std::env::temp_dir().join(format!("admin-bff-winners-{}-{}.sqlite", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let path_str = path.to_string_lossy().into_owned();
        let _repository = SqliteRepository::open(&path_str).unwrap();
        {
            let connection = Connection::open(&path_str).unwrap();
            connection.execute("INSERT INTO players(id,name,created_at) VALUES(101,'Calling Station A',1),(102,'Calling Station B',1)", []).unwrap();
            connection.execute("INSERT INTO matches(status,requested_games,created_at,finished_at) VALUES('running',3,1000,NULL)", []).unwrap();
            let match_id = connection.last_insert_rowid();
            for (status, completed_hands, final_a, final_b) in [("completed", 2, 150, 50), ("completed", 2, 100, 100), ("running", 1, 120, 80)] {
                connection.execute("INSERT INTO games(status,variant,requested_hands,completed_hands,small_blind,big_blind,initial_stack,seed,created_at,finished_at,match_id) VALUES(?1,'texas_holdem',2,?2,1,2,100,42,1000,?3,?4)", params![status, completed_hands, if status == "completed" { Some(2000) } else { None }, match_id]).unwrap();
                let game_id = connection.last_insert_rowid();
                connection.execute("INSERT INTO game_players(game_id,player_id,seat,starting_stack,final_stack,chip_delta) VALUES(?1,101,0,100,?2,?2-100),(?1,102,1,100,?3,?3-100)", params![game_id, final_a, final_b]).unwrap();
            }
        }
        let listed = list_matches(&path_str, &json!({})).unwrap();
        let games = listed["matches"][0]["games"].as_array().unwrap();
        assert_eq!(games[0]["winners"], json!([{"player_id":"101","name":"Calling Station A"}]));
        assert_eq!(games[1]["winners"], json!([{"player_id":"101","name":"Calling Station A"},{"player_id":"102","name":"Calling Station B"}]));
        assert_eq!(games[2]["winners"], json!([]));
        let fetched = get_match(&path_str, &json!({"match_id":listed["matches"][0]["match_id"]})).unwrap();
        assert_eq!(fetched["match"]["games"], listed["matches"][0]["games"]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn backfills_legacy_games_into_single_game_matches() {
        let path = std::env::temp_dir().join(format!("admin-bff-legacy-{}-{}.sqlite", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let path_str = path.to_string_lossy().into_owned();
        let _repository = SqliteRepository::open(&path_str).unwrap();
        {
            let connection = Connection::open(&path_str).unwrap();
            connection.execute("INSERT INTO games(status,variant,requested_hands,small_blind,big_blind,initial_stack,seed,created_at,finished_at) VALUES('completed','texas_holdem',2,1,2,100,42,1000,2000)", []).unwrap();
        }
        backfill_legacy_matches(&path_str).unwrap();
        backfill_legacy_matches(&path_str).unwrap();
        let connection = Connection::open(&path_str).unwrap();
        let legacy_match_id: i64 = connection.query_row("SELECT match_id FROM games WHERE id=1", [], |row| row.get(0)).unwrap();
        let (status, requested_games, created_at, finished_at): (String, i64, i64, Option<i64>) = connection.query_row("SELECT status,requested_games,created_at,finished_at FROM matches WHERE id=?1", [legacy_match_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))).unwrap();
        let total_matches: i64 = connection.query_row("SELECT COUNT(*) FROM matches", [], |row| row.get(0)).unwrap();
        let listed = list_matches(&path_str, &json!({})).unwrap();
        assert_eq!(status, "completed");
        assert_eq!(requested_games, 1);
        assert_eq!(created_at, 1000);
        assert_eq!(finished_at, Some(2000));
        assert_eq!(total_matches, 1);
        assert_eq!(listed["matches"][0]["match_id"], json!(legacy_match_id.to_string()));
        assert_eq!(listed["matches"][0]["games"][0]["game_id"], json!("1"));
        drop(connection);
        let _ = std::fs::remove_file(&path);
    }

    use matcher::{
        HandContext, PreviousHandSummary, PublicAction, PublicActionKind, PublicPlayerStack,
    };
    use poker_core::{HandId, LegalActions, PlayerView, PotAward, PublicView, Street};

    fn sample_observation() -> PlayerObservation {
        let players = vec![
            PlayerView {
                id: PlayerId(101),
                seat: 1,
                stack: Chips(90),
                street_contribution: Chips(10),
                total_contribution: Chips(20),
                folded: false,
                all_in: false,
                hole_cards: Some([
                    Card::new(Rank::Ace, Suit::Spades),
                    Card::new(Rank::King, Suit::Hearts),
                ]),
            },
            PlayerView {
                id: PlayerId(202),
                seat: 2,
                stack: Chips(80),
                street_contribution: Chips(0),
                total_contribution: Chips(10),
                folded: false,
                all_in: false,
                hole_cards: None,
            },
            PlayerView {
                id: PlayerId(303),
                seat: 3,
                stack: Chips(80),
                street_contribution: Chips(0),
                total_contribution: Chips(10),
                folded: false,
                all_in: false,
                hole_cards: None,
            },
        ];
        let view = PublicView {
            hand_id: HandId(4),
            street: Street::Flop,
            board: vec![
                Card::new(Rank::Two, Suit::Clubs),
                Card::new(Rank::Seven, Suit::Diamonds),
                Card::new(Rank::Jack, Suit::Hearts),
            ],
            actor: Some(PlayerId(101)),
            pot: Chips(40),
            players,
        };
        let starting_stacks = vec![
            PublicPlayerStack {
                player_id: PlayerId(101),
                seat: 1,
                stack: Chips(100),
            },
            PublicPlayerStack {
                player_id: PlayerId(202),
                seat: 2,
                stack: Chips(100),
            },
            PublicPlayerStack {
                player_id: PlayerId(303),
                seat: 3,
                stack: Chips(100),
            },
        ];
        let hand = HandContext {
            hand_number: 4,
            hand_id: HandId(4),
            button_player_id: PlayerId(202),
            small_blind: Chips(1),
            big_blind: Chips(2),
            starting_stacks: starting_stacks.clone(),
            actions: vec![
                PublicAction {
                    street: Street::Preflop,
                    player_id: PlayerId(202),
                    kind: PublicActionKind::PostSmallBlind,
                    total: Chips(1),
                },
                PublicAction {
                    street: Street::Preflop,
                    player_id: PlayerId(303),
                    kind: PublicActionKind::PostBigBlind,
                    total: Chips(2),
                },
                PublicAction {
                    street: Street::Preflop,
                    player_id: PlayerId(101),
                    kind: PublicActionKind::RaiseTo,
                    total: Chips(10),
                },
                PublicAction {
                    street: Street::Flop,
                    player_id: PlayerId(101),
                    kind: PublicActionKind::Bet,
                    total: Chips(10),
                },
            ],
        };
        let previous_hands = (1..=3)
            .map(|number| PreviousHandSummary {
                hand_number: number,
                hand_id: HandId(number as u64),
                button_player_id: PlayerId(101 + number as u64 % 3),
                small_blind: Chips(1),
                big_blind: Chips(2),
                starting_stacks: starting_stacks.clone(),
                board: vec![
                    Card::new(Rank::Two, Suit::Clubs),
                    Card::new(Rank::Seven, Suit::Diamonds),
                    Card::new(Rank::Jack, Suit::Hearts),
                    Card::new(Rank::Ten, Suit::Diamonds),
                    Card::new(Rank::Nine, Suit::Spades),
                ],
                actions: vec![
                    PublicAction {
                        street: Street::Preflop,
                        player_id: PlayerId(202),
                        kind: PublicActionKind::PostSmallBlind,
                        total: Chips(1),
                    },
                    PublicAction {
                        street: Street::Preflop,
                        player_id: PlayerId(303),
                        kind: PublicActionKind::PostBigBlind,
                        total: Chips(2),
                    },
                    PublicAction {
                        street: Street::Preflop,
                        player_id: PlayerId(101),
                        kind: PublicActionKind::Fold,
                        total: Chips(0),
                    },
                ],
                awards: vec![PotAward {
                    amount: Chips(3),
                    winners: vec![PlayerId(202)],
                }],
                final_stacks: starting_stacks.clone(),
            })
            .collect();
        PlayerObservation {
            player_id: PlayerId(101),
            view,
            legal_actions: LegalActions {
                to_call: Chips(0),
                can_fold: true,
                can_check: true,
                can_call: false,
                min_raise_to: Some(Chips(2)),
                max_raise_to: Some(Chips(90)),
            },
            hand,
            previous_hands,
        }
    }

    #[test]
    fn decision_request_serializes_hand_context_and_bounded_previous_hands() {
        let observation = sample_observation();
        let request = decision_request_json(&observation, "request-1", "9", 0);
        assert_eq!(request["protocol_version"], json!(1));
        assert_eq!(request["type"], json!("decision_request"));
        assert_eq!(request["request_id"], json!("request-1"));
        assert_eq!(request["game_id"], json!("9"));
        assert_eq!(request["hand_id"], json!("4"));
        assert_eq!(request["player_id"], json!("101"));
        assert!(request.get("previous_hands").is_none());

        let hand = &request["hand"];
        assert_eq!(hand["hand_number"], json!("4"));
        assert_eq!(hand["hand_id"], json!("4"));
        assert_eq!(hand["button_player_id"], json!("202"));
        assert_eq!(hand["small_blind"], json!("1"));
        assert_eq!(hand["big_blind"], json!("2"));
        assert_eq!(hand["starting_stacks"][0]["player_id"], json!("101"));
        assert_eq!(hand["starting_stacks"][0]["seat"], json!(1));
        assert_eq!(hand["starting_stacks"][0]["stack"], json!("100"));
        assert_eq!(
            hand["actions"],
            json!([
                {"street":"preflop","player_id":"202","kind":"post_small_blind","total":"1"},
                {"street":"preflop","player_id":"303","kind":"post_big_blind","total":"2"},
                {"street":"preflop","player_id":"101","kind":"raise_to","total":"10"},
                {"street":"flop","player_id":"101","kind":"bet","total":"10"}
            ])
        );
        assert!(!json!(hand).to_string().contains("hole_cards"));
        assert!(!json!(hand).to_string().contains("ranks"));

        let players = request["observation"]["players"].as_array().unwrap();
        assert_eq!(players[0]["id"], json!("101"));
        assert_eq!(players[0]["hole_cards"], json!(["As", "Kh"]));
        for player in &players[1..] {
            assert!(player["hole_cards"].is_null());
        }
        assert_eq!(request["observation"]["pot"], json!("40"));
        assert_eq!(request["observation"]["legal_actions"]["to_call"], json!("0"));
        assert_eq!(
            request["observation"]["legal_actions"]["max_raise_to"],
            json!("90")
        );

        let bounded = decision_request_json(&observation, "request-2", "9", 2);
        let previous = bounded["previous_hands"].as_array().unwrap();
        assert_eq!(previous.len(), 2);
        assert_eq!(previous[0]["hand_number"], json!("2"));
        assert_eq!(previous[1]["hand_number"], json!("3"));
        assert_eq!(previous[0]["starting_stacks"][0]["stack"], json!("100"));
        assert_eq!(
            previous[0]["actions"][2],
            json!({"street":"preflop","player_id":"101","kind":"fold","total":"0"})
        );
        assert_eq!(previous[0]["awards"][0]["amount"], json!("3"));
        assert_eq!(previous[0]["final_stacks"][1]["stack"], json!("100"));
        assert_eq!(previous[0]["board"].as_array().unwrap().len(), 5);
        assert!(!json!(previous).to_string().contains("hole_cards"));
        assert!(!json!(previous).to_string().contains("ranks"));

        let unbounded_but_available = decision_request_json(&observation, "request-3", "9", 10);
        assert_eq!(
            unbounded_but_available["previous_hands"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert_eq!(MAX_PREVIOUS_HANDS, 10);
        assert_eq!(DEFAULT_DECISION_TIMEOUT_MS, 10_000);
        assert_eq!(DEFAULT_STARTUP_TIMEOUT_MS, 15_000);
        let deadline_config = BotRuntimeConfig {
            decision_timeout: Duration::from_millis(DEFAULT_DECISION_TIMEOUT_MS),
            startup_timeout: Duration::from_millis(DEFAULT_STARTUP_TIMEOUT_MS),
            previous_hands: 0,
        };
        assert_eq!(decision_budget(1, deadline_config), Duration::from_millis(15_000));
        assert_eq!(decision_budget(2, deadline_config), Duration::from_millis(10_000));
    }

    #[test]
    fn stderr_diagnostic_sanitizer_removes_control_characters_and_bounds_output() {
        let sanitized = sanitize_diagnostic("line1\r\n\twarning\x07  spaced\n");
        assert_eq!(sanitized, "line1 warning spaced");
        assert!(!sanitized.contains('\n') && !sanitized.contains('\r'));
        let long = "x".repeat(MAX_STDERR_LINE_BYTES * 2);
        let sanitized = sanitize_diagnostic(&long);
        assert!(sanitized.len() <= MAX_STDERR_LINE_BYTES + 3);
        assert!(sanitized.ends_with("..."));
    }

    #[test]
    fn slow_bot_hits_configurable_startup_deadline_with_sanitized_error() {
        let (events, _) = broadcast::channel(16);
        let spec = BotSpec {
            id: "slow-test".into(),
            name: "Slow Test".into(),
            player_id: 7,
            program: "/bin/sleep".into(),
            args: vec!["5".into()],
        };
        let config = BotRuntimeConfig {
            decision_timeout: Duration::from_millis(40),
            startup_timeout: Duration::from_millis(50),
            previous_hands: 0,
        };
        let mut agent = ProcessAgent::new(
            spec,
            Arc::new(AtomicU64::new(9)),
            events,
            config,
        );
        let started = std::time::Instant::now();
        let error = agent.choose_action(&sample_observation()).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(
            error.0.contains("exceeded 50 ms startup deadline"),
            "unexpected error: {error}"
        );
        assert!(!error.0.contains('\n') && !error.0.contains('\r'));
    }

    #[test]
    fn unlaunchable_bot_reports_sanitized_startup_failure() {
        let (events, _) = broadcast::channel(16);
        let spec = BotSpec {
            id: "missing-test".into(),
            name: "Missing Test".into(),
            player_id: 8,
            program: "/nonexistent/bot/binary".into(),
            args: Vec::new(),
        };
        let config = BotRuntimeConfig {
            decision_timeout: Duration::from_millis(100),
            startup_timeout: Duration::from_millis(100),
            previous_hands: 0,
        };
        let mut agent = ProcessAgent::new(
            spec,
            Arc::new(AtomicU64::new(9)),
            events,
            config,
        );
        let error = agent.choose_action(&sample_observation()).unwrap_err();
        assert!(error.0.contains("could not launch registered bot"), "{error}");
        assert!(!error.0.contains('\n') && !error.0.contains('\r'));
    }

    #[test]
    fn runtime_timeout_and_history_configuration_is_validated() {
        assert_eq!(parse_bounded_config_value("TEST", None, 100, 1, 1000).unwrap(), 100);
        assert_eq!(parse_bounded_config_value("TEST", Some("250"), 100, 1, 1000).unwrap(), 250);
        for invalid in ["0", "1001", "abc", "-1", ""] {
            assert!(
                parse_bounded_config_value("TEST", Some(invalid), 100, 1, 1000).is_err(),
                "expected {invalid:?} to be rejected"
            );
        }
        assert_eq!(
            parse_bounded_config_value(
                "ADMIN_BOT_PREVIOUS_HANDS",
                Some("10"),
                0,
                0,
                MAX_PREVIOUS_HANDS as u64
            )
            .unwrap(),
            10
        );
        assert!(parse_bounded_config_value(
            "ADMIN_BOT_PREVIOUS_HANDS",
            Some("11"),
            0,
            0,
            MAX_PREVIOUS_HANDS as u64
        )
        .is_err());
    }
}
