use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::env;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const DEFAULT_API_URL: &str = "http://127.0.0.1:8080";
const DEFAULT_TIMEOUT_MS: u64 = 9_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub base_path: String,
}

impl Endpoint {
    pub fn act_path(&self) -> String {
        if self.base_path.is_empty() {
            "/v1/act".to_string()
        } else {
            format!("{}/v1/act", self.base_path)
        }
    }

    pub fn host_header(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestOptions {
    pub sample: bool,
    pub seed: Option<u64>,
}

impl Default for RequestOptions {
    fn default() -> Self {
        Self {
            sample: false,
            seed: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub endpoint: Endpoint,
    pub token: Option<String>,
    pub timeout: Duration,
    pub debug: bool,
    pub request_options: RequestOptions,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let api_url = env::var("SHARINGAN_API_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_API_URL.to_string());
        let endpoint = parse_loopback_url(&api_url)?;
        let token = match env::var("SHARINGAN_API_TOKEN") {
            Ok(value) if !value.is_empty() => {
                if value
                    .chars()
                    .any(|ch| ch.is_control() || ch.is_whitespace())
                {
                    return Err("SHARINGAN_API_TOKEN contains whitespace or control characters".into());
                }
                Some(value)
            }
            _ => None,
        };
        let timeout_ms = match env::var("SHARINGAN_BRIDGE_TIMEOUT_MS") {
            Ok(raw) => raw
                .parse::<u64>()
                .ok()
                .filter(|value| (1..=3_600_000).contains(value))
                .ok_or("SHARINGAN_BRIDGE_TIMEOUT_MS must be an integer between 1 and 3600000")?,
            Err(_) => DEFAULT_TIMEOUT_MS,
        };
        let debug = matches!(
            env::var("SHARINGAN_ADAPTER_DEBUG")
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "1" | "true" | "yes" | "on"
        );
        let sample = match env::var("SHARINGAN_BRIDGE_SAMPLE") {
            Ok(value) => match value.to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => true,
                "0" | "false" | "no" | "off" | "" => false,
                _ => {
                    return Err(
                        "SHARINGAN_BRIDGE_SAMPLE must be one of 0/1/true/false/on/off"
                            .into(),
                    )
                }
            },
            Err(_) => false,
        };
        let seed = match env::var("SHARINGAN_BRIDGE_SEED") {
            Ok(raw) if !raw.trim().is_empty() => Some(
                raw.trim()
                    .parse::<u64>()
                    .map_err(|_| "SHARINGAN_BRIDGE_SEED must be an unsigned integer")?,
            ),
            _ => None,
        };
        Ok(Self {
            endpoint,
            token,
            timeout: Duration::from_millis(timeout_ms),
            debug,
            request_options: RequestOptions { sample, seed },
        })
    }
}

pub fn parse_loopback_url(raw: &str) -> Result<Endpoint, String> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("http://")
        .ok_or("SHARINGAN_API_URL must use plain http:// on a loopback host")?;
    if rest.contains('?') || rest.contains('#') || rest.contains('@') {
        return Err("SHARINGAN_API_URL cannot contain userinfo, a query, or a fragment".into());
    }
    let (authority, path_part) = match rest.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (rest, String::new()),
    };
    if authority.is_empty() {
        return Err("SHARINGAN_API_URL is missing a host".into());
    }
    let (host, port) = if let Some(after) = authority.strip_prefix('[') {
        let (host, tail) = after
            .split_once(']')
            .ok_or("SHARINGAN_API_URL has an invalid IPv6 host")?;
        let port = if let Some(port) = tail.strip_prefix(':') {
            parse_port(port)?
        } else if tail.is_empty() {
            80
        } else {
            return Err("SHARINGAN_API_URL has an invalid IPv6 authority".into());
        };
        (host.to_string(), port)
    } else if let Some((host, port)) = authority.split_once(':') {
        (host.to_string(), parse_port(port)?)
    } else {
        (authority.to_string(), 80)
    };
    if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
        return Err(format!(
            "SHARINGAN_API_URL must point to loopback (127.0.0.1, localhost, or ::1), got {host:?}"
        ));
    }
    let base_path = if path_part.is_empty() || path_part == "/" {
        String::new()
    } else {
        path_part.trim_end_matches('/').to_string()
    };
    if base_path
        .bytes()
        .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
    {
        return Err("SHARINGAN_API_URL path contains whitespace or control characters".into());
    }
    Ok(Endpoint {
        host,
        port,
        base_path,
    })
}

fn parse_port(raw: &str) -> Result<u16, String> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("SHARINGAN_API_URL has an invalid port".into());
    }
    let port: u16 = raw
        .parse()
        .map_err(|_| "SHARINGAN_API_URL port is out of range")?;
    if port == 0 {
        return Err("SHARINGAN_API_URL port must be nonzero".into());
    }
    Ok(port)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegalActions {
    pub to_call: i64,
    pub can_fold: bool,
    pub can_check: bool,
    pub can_call: bool,
    pub min_raise_to: Option<i64>,
    pub max_raise_to: Option<i64>,
}

impl LegalActions {
    pub fn can_raise(&self) -> bool {
        self.min_raise_to.is_some() && self.max_raise_to.is_some()
    }
}

#[derive(Clone, Debug)]
struct StackEntry {
    player_id: String,
    seat: u16,
    stack: i64,
}

#[derive(Clone, Debug)]
struct HistoryAction {
    street: String,
    player_id: String,
    kind: String,
    total: i64,
}

#[derive(Clone, Debug)]
struct HandContext {
    button_player_id: String,
    small_blind: i64,
    big_blind: i64,
    starting_stacks: Vec<StackEntry>,
    actions: Vec<HistoryAction>,
}

#[derive(Clone, Debug)]
struct ObservedPlayer {
    id: String,
    seat: u16,
    street_contribution: i64,
    hole_cards: Option<[String; 2]>,
}

#[derive(Clone, Debug)]
struct Observation {
    board: Vec<String>,
    players: Vec<ObservedPlayer>,
    legal: LegalActions,
}

#[derive(Clone, Debug)]
pub struct ParsedRequest {
    pub request_id: String,
    pub game_id: String,
    pub hand_id: String,
    pub player_id: String,
    hand: HandContext,
    observation: Observation,
    own_cards: [String; 2],
}

#[derive(Clone, Debug)]
pub struct PreparedDecision {
    pub request_id: String,
    pub hand_id: String,
    pub legal: LegalActions,
    pub hero_street_contribution: i64,
    pub current_bet: i64,
    pub act_request: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtocolAction {
    pub kind: &'static str,
    pub total: Option<i64>,
}

impl ProtocolAction {
    pub fn to_response_json(&self, request_id: &str) -> Value {
        let mut action = Map::new();
        action.insert(
            "kind".to_string(),
            Value::String(self.kind.to_string()),
        );
        if let Some(total) = self.total {
            action.insert("total".to_string(), Value::String(total.to_string()));
        }
        json!({
            "protocol_version": 1,
            "type": "decision",
            "request_id": request_id,
            "action": Value::Object(action),
        })
    }
}

fn as_object<'a>(value: &'a Value, path: &str) -> Result<&'a Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| format!("{path} must be an object"))
}

fn required<'a>(
    object: &'a Map<String, Value>,
    key: &str,
    path: &str,
) -> Result<&'a Value, String> {
    object
        .get(key)
        .ok_or_else(|| format!("{path}.{key} is required"))
}

fn required_str<'a>(
    object: &'a Map<String, Value>,
    key: &str,
    path: &str,
) -> Result<&'a str, String> {
    required(object, key, path)?
        .as_str()
        .ok_or_else(|| format!("{path}.{key} must be a string"))
}

fn required_bool(object: &Map<String, Value>, key: &str, path: &str) -> Result<bool, String> {
    required(object, key, path)?
        .as_bool()
        .ok_or_else(|| format!("{path}.{key} must be a boolean"))
}

fn decimal_value(value: &Value, path: &str, minimum: i64) -> Result<i64, String> {
    let text = value
        .as_str()
        .ok_or_else(|| format!("{path} must be a decimal string"))?;
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("{path} must be an unsigned decimal string"));
    }
    let parsed: i64 = text
        .parse()
        .map_err(|_| format!("{path} exceeds the supported signed 64-bit chip range"))?;
    if parsed < minimum {
        return Err(format!("{path} must be at least {minimum}"));
    }
    Ok(parsed)
}

fn decimal_field(
    object: &Map<String, Value>,
    key: &str,
    path: &str,
    minimum: i64,
) -> Result<i64, String> {
    decimal_value(
        required(object, key, path)?,
        &format!("{path}.{key}"),
        minimum,
    )
}

fn decimal_player_id(object: &Map<String, Value>, key: &str, path: &str) -> Result<String, String> {
    let value = required_str(object, key, path)?;
    decimal_value(
        &Value::String(value.to_string()),
        &format!("{path}.{key}"),
        0,
    )?;
    Ok(value.to_string())
}

fn seat_value(value: &Value, path: &str) -> Result<u16, String> {
    let seat = value
        .as_u64()
        .ok_or_else(|| format!("{path} must be a nonnegative integer"))?;
    if seat > u16::MAX as u64 {
        return Err(format!("{path} exceeds the supported seat range"));
    }
    Ok(seat as u16)
}

fn required_seat(object: &Map<String, Value>, key: &str, path: &str) -> Result<u16, String> {
    seat_value(
        required(object, key, path)?,
        &format!("{path}.{key}"),
    )
}

fn valid_street(street: &str) -> bool {
    matches!(street, "preflop" | "flop" | "turn" | "river")
}

fn expected_board_len(street: &str) -> Option<usize> {
    match street {
        "preflop" => Some(0),
        "flop" => Some(3),
        "turn" => Some(4),
        "river" => Some(5),
        _ => None,
    }
}

fn valid_card(card: &str) -> bool {
    let bytes = card.as_bytes();
    if bytes.len() != 2 {
        return false;
    }
    let rank = matches!(
        bytes[0],
        b'2' | b'3'
            | b'4'
            | b'5'
            | b'6'
            | b'7'
            | b'8'
            | b'9'
            | b'T'
            | b'J'
            | b'Q'
            | b'K'
            | b'A'
    );
    let suit = matches!(bytes[1], b'c' | b'd' | b'h' | b's');
    rank && suit
}

fn valid_history_kind(kind: &str) -> bool {
    matches!(
        kind,
        "post_small_blind"
            | "post_big_blind"
            | "fold"
            | "check"
            | "call"
            | "bet"
            | "raise_to"
            | "all_in"
    )
}

fn parse_stacks(value: &Value, path: &str) -> Result<Vec<StackEntry>, String> {
    let array = value
        .as_array()
        .ok_or_else(|| format!("{path} must be an array"))?;
    if array.is_empty() {
        return Err(format!("{path} must not be empty"));
    }
    let mut ids = HashSet::new();
    let mut seats = HashSet::new();
    let mut stacks = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let item_path = format!("{path}[{index}]");
        let object = as_object(item, &item_path)?;
        let player_id = decimal_player_id(object, "player_id", &item_path)?;
        let seat = required_seat(object, "seat", &item_path)?;
        let stack = decimal_field(object, "stack", &item_path, 0)?;
        if !ids.insert(player_id.clone()) {
            return Err(format!(
                "{item_path}.player_id duplicates another starting stack"
            ));
        }
        if !seats.insert(seat) {
            return Err(format!("{item_path}.seat duplicates another starting stack"));
        }
        stacks.push(StackEntry {
            player_id,
            seat,
            stack,
        });
    }
    Ok(stacks)
}

fn parse_history_actions(value: &Value, path: &str) -> Result<Vec<HistoryAction>, String> {
    let array = value
        .as_array()
        .ok_or_else(|| format!("{path} must be an array"))?;
    let mut actions = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let item_path = format!("{path}[{index}]");
        let object = as_object(item, &item_path)?;
        let street = required_str(object, "street", &item_path)?.to_string();
        if !valid_street(&street) {
            return Err(format!("{item_path}.street is not a supported street"));
        }
        let player_id = decimal_player_id(object, "player_id", &item_path)?;
        let kind = required_str(object, "kind", &item_path)?.to_string();
        if !valid_history_kind(&kind) {
            return Err(format!("{item_path}.kind is not a supported public action kind"));
        }
        let total = decimal_field(object, "total", &item_path, 0)?;
        actions.push(HistoryAction {
            street,
            player_id,
            kind,
            total,
        });
    }
    Ok(actions)
}

fn parse_hand_context(
    value: &Value,
    envelope_hand_id: &str,
    path: &str,
) -> Result<HandContext, String> {
    let object = as_object(value, path)?;
    decimal_field(object, "hand_number", path, 0)?;
    let hand_id = required_str(object, "hand_id", path)?;
    decimal_value(&Value::String(hand_id.to_string()), &format!("{path}.hand_id"), 0)?;
    if hand_id != envelope_hand_id {
        return Err(format!("{path}.hand_id does not match request.hand_id"));
    }
    let button_player_id = decimal_player_id(object, "button_player_id", path)?;
    let small_blind = decimal_field(object, "small_blind", path, 1)?;
    let big_blind = decimal_field(object, "big_blind", path, 1)?;
    if small_blind > big_blind {
        return Err(format!("{path}.small_blind must not exceed {path}.big_blind"));
    }
    let starting_stacks = parse_stacks(
        required(object, "starting_stacks", path)?,
        &format!("{path}.starting_stacks"),
    )?;
    let actions = parse_history_actions(
        required(object, "actions", path)?,
        &format!("{path}.actions"),
    )?;
    Ok(HandContext {
        button_player_id,
        small_blind,
        big_blind,
        starting_stacks,
        actions,
    })
}

fn parse_board(value: &Value, street: &str, path: &str) -> Result<Vec<String>, String> {
    let array = value
        .as_array()
        .ok_or_else(|| format!("{path} must be an array"))?;
    let expected = expected_board_len(street)
        .ok_or_else(|| format!("request.observation.street is not a supported street"))?;
    if array.len() != expected {
        return Err(format!(
            "{path} must contain {expected} cards for {street}, got {}",
            array.len()
        ));
    }
    let mut cards = Vec::with_capacity(array.len());
    let mut seen = HashSet::new();
    for (index, item) in array.iter().enumerate() {
        let item_path = format!("{path}[{index}]");
        let card = item
            .as_str()
            .ok_or_else(|| format!("{item_path} must be a card string"))?;
        if !valid_card(card) {
            return Err(format!("{item_path} is not a valid card code"));
        }
        if !seen.insert(card.to_string()) {
            return Err(format!("{path} contains duplicate card {card}"));
        }
        cards.push(card.to_string());
    }
    Ok(cards)
}

fn parse_own_cards(value: &Value, path: &str) -> Result<[String; 2], String> {
    let array = value
        .as_array()
        .ok_or_else(|| format!("{path} must be an array"))?;
    if array.len() != 2 {
        return Err(format!("{path} must contain exactly two cards"));
    }
    let first = array[0]
        .as_str()
        .ok_or_else(|| format!("{path}[0] must be a card string"))?;
    let second = array[1]
        .as_str()
        .ok_or_else(|| format!("{path}[1] must be a card string"))?;
    if !valid_card(first) || !valid_card(second) {
        return Err(format!("{path} contains an invalid card code"));
    }
    if first == second {
        return Err(format!("{path} must contain two distinct cards"));
    }
    Ok([first.to_string(), second.to_string()])
}

fn parse_observation(
    value: &Value,
    player_id: &str,
    path: &str,
) -> Result<(Observation, [String; 2]), String> {
    let object = as_object(value, path)?;
    let street = required_str(object, "street", path)?.to_string();
    if !valid_street(&street) {
        return Err(format!("{path}.street is not a supported street"));
    }
    let board = parse_board(
        required(object, "board", path)?,
        &street,
        &format!("{path}.board"),
    )?;
    let pot = decimal_field(object, "pot", path, 0)?;
    let actor = decimal_player_id(object, "actor", path)?;
    if actor != player_id {
        return Err(format!("{path}.actor must match request.player_id"));
    }
    let players_value = required(object, "players", path)?
        .as_array()
        .ok_or_else(|| format!("{path}.players must be an array"))?;
    if players_value.len() < 2 {
        return Err(format!("{path}.players must contain at least two players"));
    }
    let mut ids = HashSet::new();
    let mut seats = HashSet::new();
    let mut players = Vec::with_capacity(players_value.len());
    let mut own_cards = None;
    for (index, item) in players_value.iter().enumerate() {
        let item_path = format!("{path}.players[{index}]");
        let player = as_object(item, &item_path)?;
        let id = decimal_player_id(player, "id", &item_path)?;
        let seat = required_seat(player, "seat", &item_path)?;
        let stack = decimal_field(player, "stack", &item_path, 0)?;
        let street_contribution = decimal_field(player, "street_contribution", &item_path, 0)?;
        let total_contribution = decimal_field(player, "total_contribution", &item_path, 0)?;
        let folded = required_bool(player, "folded", &item_path)?;
        let all_in = required_bool(player, "all_in", &item_path)?;
        if !ids.insert(id.clone()) {
            return Err(format!("{item_path}.id duplicates another observed player"));
        }
        if !seats.insert(seat) {
            return Err(format!("{item_path}.seat duplicates another observed player"));
        }
        let hole_cards = if id == player_id {
            let cards = parse_own_cards(
                required(player, "hole_cards", &item_path)?,
                &format!("{item_path}.hole_cards"),
            )?;
            own_cards = Some(cards.clone());
            Some(cards)
        } else {
            // Opponent hole_cards are deliberately never read, validated, or retained.
            None
        };
        let _ = (stack, total_contribution, folded, all_in);
        players.push(ObservedPlayer {
            id,
            seat,
            street_contribution,
            hole_cards,
        });
    }
    let own_cards = own_cards
        .ok_or_else(|| format!("{path}.players does not contain acting player_id {player_id}"))?;
    for card in &own_cards {
        if board.contains(card) {
            return Err(format!("{path} own hole cards overlap with the board"));
        }
    }
    let legal = parse_legal_actions(
        required(object, "legal_actions", path)?,
        &format!("{path}.legal_actions"),
    )?;
    let _ = (pot, actor);
    Ok((
        Observation {
            board,
            players,
            legal,
        },
        own_cards,
    ))
}

fn parse_legal_actions(value: &Value, path: &str) -> Result<LegalActions, String> {
    let object = as_object(value, path)?;
    let to_call = decimal_field(object, "to_call", path, 0)?;
    let can_fold = required_bool(object, "can_fold", path)?;
    let can_check = required_bool(object, "can_check", path)?;
    let can_call = required_bool(object, "can_call", path)?;
    let parse_bound = |key: &str| -> Result<Option<i64>, String> {
        match object.get(key) {
            None => Ok(None),
            Some(Value::Null) => Ok(None),
            Some(value) => Ok(Some(decimal_value(
                value,
                &format!("{path}.{key}"),
                1,
            )?)),
        }
    };
    let min_raise_to = parse_bound("min_raise_to")?;
    let max_raise_to = parse_bound("max_raise_to")?;
    if min_raise_to.is_some() != max_raise_to.is_some() {
        return Err(format!(
            "{path}.min_raise_to and {path}.max_raise_to must both be present or both be null"
        ));
    }
    if let (Some(min), Some(max)) = (min_raise_to, max_raise_to) {
        if min > max {
            return Err(format!("{path}.min_raise_to must not exceed max_raise_to"));
        }
    }
    Ok(LegalActions {
        to_call,
        can_fold,
        can_check,
        can_call,
        min_raise_to,
        max_raise_to,
    })
}

fn validate_context_consistency(
    hand: &HandContext,
    observation: &Observation,
) -> Result<(), String> {
    let mut starting = HashMap::new();
    for entry in &hand.starting_stacks {
        starting.insert(entry.player_id.as_str(), entry.seat);
    }
    if starting.len() != observation.players.len() {
        return Err(
            "request.hand.starting_stacks and request.observation.players must describe the same players"
                .into(),
        );
    }
    for player in &observation.players {
        match starting.get(player.id.as_str()) {
            Some(seat) if *seat == player.seat => {}
            Some(_) => {
                return Err(format!(
                    "observed player {} has a seat that differs from starting_stacks",
                    player.id
                ))
            }
            None => {
                return Err(format!(
                    "observed player {} is missing from request.hand.starting_stacks",
                    player.id
                ))
            }
        }
    }
    Ok(())
}

pub fn parse_request(line: &str) -> Result<ParsedRequest, String> {
    let root: Value = serde_json::from_str(line).map_err(|error| format!("invalid JSON: {error}"))?;
    let object = as_object(&root, "request")?;
    let version = required(object, "protocol_version", "request")?
        .as_u64()
        .ok_or("request.protocol_version must be the integer 1")?;
    if version != 1 {
        return Err(format!("unsupported protocol_version {version}; expected 1"));
    }
    let message_type = required_str(object, "type", "request")?;
    if message_type != "decision_request" {
        return Err(format!("unsupported message type {message_type:?}"));
    }
    let request_id = required_str(object, "request_id", "request")?.to_string();
    let game_id = decimal_player_id(object, "game_id", "request")?;
    let hand_id = decimal_player_id(object, "hand_id", "request")?;
    let player_id = decimal_player_id(object, "player_id", "request")?;

    let hand_value = object
        .get("hand")
        .ok_or("missing request.hand context; Poker Sharingan requires Protocol v1 public hand history")?;
    let hand = parse_hand_context(hand_value, &hand_id, "request.hand")?;
    let (observation, own_cards) = parse_observation(
        required(object, "observation", "request")?,
        &player_id,
        "request.observation",
    )?;
    validate_context_consistency(&hand, &observation)?;

    Ok(ParsedRequest {
        request_id,
        game_id,
        hand_id,
        player_id,
        hand,
        observation,
        own_cards,
    })
}

fn map_history_kind(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "post_small_blind" => "post_sb",
        "post_big_blind" => "post_bb",
        "fold" => "fold",
        "check" => "check",
        "call" => "call",
        "bet" => "bet",
        "raise_to" => "raise",
        "all_in" => "all_in",
        _ => return None,
    })
}

fn history_includes_to(kind: &str) -> bool {
    !matches!(kind, "fold" | "check")
}

pub fn prepare_for_server(
    request: &ParsedRequest,
    options: RequestOptions,
) -> Result<PreparedDecision, String> {
    let mut dealt: Vec<&StackEntry> = request
        .hand
        .starting_stacks
        .iter()
        .filter(|entry| entry.stack > 0)
        .collect();
    dealt.sort_by_key(|entry| entry.seat);
    if !(2..=6).contains(&dealt.len()) {
        return Err(format!(
            "Poker Sharingan supports 2 to 6 dealt-in players; found {}",
            dealt.len()
        ));
    }
    let mut seats = HashMap::new();
    for (index, entry) in dealt.iter().enumerate() {
        seats.insert(entry.player_id.as_str(), index as i64);
    }
    let button_seat = *seats.get(request.hand.button_player_id.as_str()).ok_or(
        "request.hand.button_player_id is not among the dealt-in players",
    )?;
    let hero_seat = *seats
        .get(request.player_id.as_str())
        .ok_or("request.player_id is not among the dealt-in players")?;

    let own_player = request
        .observation
        .players
        .iter()
        .find(|player| player.id == request.player_id)
        .ok_or("request.observation.players does not contain the acting player")?;
    if own_player.hole_cards.is_none() {
        return Err("acting player hole_cards are missing".into());
    }
    let current_bet = request
        .observation
        .players
        .iter()
        .map(|player| player.street_contribution)
        .max()
        .unwrap_or(0);

    let players_json: Vec<Value> = dealt
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            json!({
                "seat": index as i64,
                "stack_start": entry.stack,
                "in_hand": true,
            })
        })
        .collect();

    let mut history_json = Vec::with_capacity(request.hand.actions.len());
    for (index, action) in request.hand.actions.iter().enumerate() {
        let seat = *seats.get(action.player_id.as_str()).ok_or_else(|| {
            format!(
                "request.hand.actions[{index}] references a player not dealt into the hand"
            )
        })?;
        let server_kind = map_history_kind(&action.kind)
            .ok_or_else(|| format!("request.hand.actions[{index}] has an unsupported action kind"))?;
        let mut entry = Map::new();
        entry.insert("street".to_string(), Value::String(action.street.clone()));
        entry.insert("seat".to_string(), Value::Number(seat.into()));
        entry.insert(
            "type".to_string(),
            Value::String(server_kind.to_string()),
        );
        if history_includes_to(&action.kind) {
            entry.insert("to".to_string(), Value::Number(action.total.into()));
        }
        history_json.push(Value::Object(entry));
    }

    let mut server_options = Map::new();
    server_options.insert("include_probs".to_string(), Value::Bool(false));
    server_options.insert("sample".to_string(), Value::Bool(options.sample));
    if let Some(seed) = options.seed {
        server_options.insert("seed".to_string(), Value::Number(seed.into()));
    }
    let act_request = json!({
        "hand_id": request.hand_id,
        "small_blind": request.hand.small_blind,
        "big_blind": request.hand.big_blind,
        "button_seat": button_seat,
        "hero_seat": hero_seat,
        "hole_cards": [request.own_cards[0], request.own_cards[1]],
        "board": request.observation.board,
        "players": players_json,
        "history": history_json,
        "options": Value::Object(server_options),
    });

    Ok(PreparedDecision {
        request_id: request.request_id.clone(),
        hand_id: request.hand_id.clone(),
        legal: request.observation.legal,
        hero_street_contribution: own_player.street_contribution,
        current_bet,
        act_request,
    })
}

fn integer_field(value: &Value, path: &str) -> Result<i64, String> {
    value
        .as_i64()
        .ok_or_else(|| format!("{path} must be an integer"))
}

fn fallback_action(
    legal: &LegalActions,
    warn: &mut dyn FnMut(&str),
    reason: &str,
) -> Result<ProtocolAction, String> {
    if legal.can_check {
        warn(&format!("{reason}; falling back to legal check"));
        return Ok(ProtocolAction {
            kind: "check",
            total: None,
        });
    }
    if legal.can_call {
        warn(&format!("{reason}; falling back to legal call"));
        return Ok(ProtocolAction {
            kind: "call",
            total: None,
        });
    }
    if legal.can_fold {
        warn(&format!("{reason}; falling back to legal fold"));
        return Ok(ProtocolAction {
            kind: "fold",
            total: None,
        });
    }
    Err(format!("{reason}; no legal action is available"))
}

pub fn map_server_response(
    prepared: &PreparedDecision,
    response: &Value,
    warn: &mut dyn FnMut(&str),
) -> Result<ProtocolAction, String> {
    let action = response
        .get("action")
        .ok_or("sharingan-serve response is missing action")?;
    let action_object = as_object(action, "response.action")?;
    let kind = required_str(action_object, "type", "response.action")?;
    let legal = prepared.legal;
    match kind {
        "fold" => {
            if legal.can_fold {
                Ok(ProtocolAction {
                    kind: "fold",
                    total: None,
                })
            } else {
                fallback_action(
                    &legal,
                    warn,
                    "sharingan-serve selected fold but legal_actions.can_fold is false",
                )
            }
        }
        "check" => {
            if legal.can_check {
                Ok(ProtocolAction {
                    kind: "check",
                    total: None,
                })
            } else if legal.can_call {
                Ok(ProtocolAction {
                    kind: "call",
                    total: None,
                })
            } else {
                fallback_action(
                    &legal,
                    warn,
                    "sharingan-serve selected check but neither check nor call is legal",
                )
            }
        }
        "call" => {
            if legal.can_call {
                Ok(ProtocolAction {
                    kind: "call",
                    total: None,
                })
            } else if legal.can_check {
                Ok(ProtocolAction {
                    kind: "check",
                    total: None,
                })
            } else {
                fallback_action(
                    &legal,
                    warn,
                    "sharingan-serve selected call but neither call nor check is legal",
                )
            }
        }
        "raise" => map_raise(action_object, prepared, warn),
        other => Err(format!(
            "sharingan-serve returned unsupported action type {other:?}"
        )),
    }
}

fn map_raise(
    action: &Map<String, Value>,
    prepared: &PreparedDecision,
    warn: &mut dyn FnMut(&str),
) -> Result<ProtocolAction, String> {
    let legal = prepared.legal;
    if !legal.can_raise() {
        return fallback_action(
            &legal,
            warn,
            "sharingan-serve selected raise but legal_actions has no raise bounds",
        );
    }
    let min = legal.min_raise_to.expect("checked");
    let max = legal.max_raise_to.expect("checked");
    if min > max {
        return Err(format!(
            "legal_actions min_raise_to {min} exceeds max_raise_to {max}"
        ));
    }
    let requested = integer_field(
        action
            .get("to")
            .ok_or("sharingan-serve raise action is missing integer to")?,
        "response.action.to",
    )?;
    let total = requested.clamp(min, max);
    if total != requested {
        warn(&format!(
            "clamped sharingan-serve raise total {requested} to legal bounds [{min}, {max}] -> {total}"
        ));
    }
    if total >= max {
        return Ok(ProtocolAction {
            kind: "all_in",
            total: None,
        });
    }
    if prepared.current_bet == 0 {
        Ok(ProtocolAction {
            kind: "bet",
            total: Some(total),
        })
    } else {
        Ok(ProtocolAction {
            kind: "raise_to",
            total: Some(total),
        })
    }
}

pub fn post_act(config: &Config, payload: &Value) -> Result<Value, String> {
    let body = serde_json::to_vec(payload)
        .map_err(|error| format!("could not encode act request: {error}"))?;
    let endpoint = &config.endpoint;
    let addresses: Vec<_> = (endpoint.host.as_str(), endpoint.port)
        .to_socket_addrs()
        .map_err(|error| format!("could not resolve sharingan-serve host: {error}"))?
        .collect();
    if addresses.is_empty() {
        return Err("sharingan-serve host did not resolve to an address".into());
    }
    let started = Instant::now();
    let mut last_error = None;
    let mut stream = None;
    for address in addresses {
        let remaining = config
            .timeout
            .checked_sub(started.elapsed())
            .unwrap_or_default();
        if remaining.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(&address, remaining) {
            Ok(connected) => {
                stream = Some(connected);
                break;
            }
            Err(error) => last_error = Some(error),
        }
    }
    let mut stream = stream.ok_or_else(|| match last_error {
        Some(error) => format!(
            "could not connect to sharingan-serve at {}:{}: {error}",
            endpoint.host, endpoint.port
        ),
        None => format!(
            "could not connect to sharingan-serve at {}:{} before timeout",
            endpoint.host, endpoint.port
        ),
    })?;
    stream
        .set_read_timeout(Some(config.timeout))
        .map_err(|error| format!("could not set read timeout: {error}"))?;
    stream
        .set_write_timeout(Some(config.timeout))
        .map_err(|error| format!("could not set write timeout: {error}"))?;

    let mut request = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        endpoint.act_path(),
        endpoint.host_header(),
        body.len()
    );
    if let Some(token) = &config.token {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .and_then(|_| stream.write_all(&body))
        .and_then(|_| stream.flush())
        .map_err(|error| format!("failed to send act request to sharingan-serve: {error}"))?;

    let mut raw = Vec::new();
    let mut buffer = [0_u8; 8192];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                if raw.len() + read > MAX_RESPONSE_BYTES {
                    return Err("sharingan-serve response exceeded size limit".into());
                }
                raw.extend_from_slice(&buffer[..read]);
            }
            Err(error) => {
                return Err(format!("failed to read act response from sharingan-serve: {error}"))
            }
        }
    }
    let (status, response_body) = parse_http_response(&raw)?;
    let value: Value = serde_json::from_slice(&response_body).map_err(|error| {
        format!("invalid JSON from sharingan-serve (HTTP {status}): {error}")
    })?;
    if status != 200 {
        let code = value
            .pointer("/error/code")
            .and_then(Value::as_str)
            .unwrap_or("error");
        let message = value
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or("request failed");
        return Err(format!(
            "sharingan-serve returned HTTP {status} ({code}): {}",
            sanitize_message(message, 240)
        ));
    }
    Ok(value)
}

fn sanitize_message(message: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for ch in message.chars().take(max_chars) {
        if ch.is_control() {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse_http_response(raw: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let header_end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or("incomplete HTTP response headers from sharingan-serve")?;
    let head = std::str::from_utf8(&raw[..header_end])
        .map_err(|_| "non-UTF8 HTTP response headers from sharingan-serve")?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().ok_or("missing HTTP status line")?;
    let mut status_parts = status_line.split_whitespace();
    let version = status_parts.next().unwrap_or_default();
    if !version.starts_with("HTTP/1.") {
        return Err("sharingan-serve returned an unsupported HTTP version".into());
    }
    let status: u16 = status_parts
        .next()
        .ok_or("missing HTTP status code")?
        .parse()
        .map_err(|_| "invalid HTTP status code from sharingan-serve")?;
    let mut content_length = None;
    let mut chunked = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Err("malformed HTTP header from sharingan-serve".into());
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim();
        match name.as_str() {
            "content-length" => {
                content_length = Some(
                    value
                        .parse::<usize>()
                        .map_err(|_| "invalid HTTP content-length from sharingan-serve")?,
                );
            }
            "transfer-encoding" => {
                if value
                    .split(',')
                    .any(|part| part.trim().eq_ignore_ascii_case("chunked"))
                {
                    chunked = true;
                }
            }
            _ => {}
        }
    }
    let body = &raw[header_end + 4..];
    let decoded = if chunked {
        decode_chunked(body)?
    } else if let Some(length) = content_length {
        if body.len() < length {
            return Err("truncated HTTP response body from sharingan-serve".into());
        }
        body[..length].to_vec()
    } else {
        body.to_vec()
    };
    Ok((status, decoded))
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    loop {
        let line_end = data
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or("truncated chunked HTTP response from sharingan-serve")?;
        let line = std::str::from_utf8(&data[..line_end])
            .map_err(|_| "invalid chunk header from sharingan-serve")?;
        let size_text = line.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| "invalid chunk size from sharingan-serve")?;
        data = &data[line_end + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size + 2 {
            return Err("truncated chunk body from sharingan-serve".into());
        }
        output.extend_from_slice(&data[..size]);
        if &data[size..size + 2] != b"\r\n" {
            return Err("malformed chunk terminator from sharingan-serve".into());
        }
        data = &data[size + 2..];
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepared(legal: LegalActions, current_bet: i64, hero_street_contribution: i64) -> PreparedDecision {
        PreparedDecision {
            request_id: "r1".into(),
            hand_id: "1".into(),
            legal,
            hero_street_contribution,
            current_bet,
            act_request: json!({}),
        }
    }

    #[test]
    fn parses_loopback_urls_and_rejects_remote_hosts() {
        assert_eq!(
            parse_loopback_url("http://127.0.0.1:8080").unwrap(),
            Endpoint {
                host: "127.0.0.1".into(),
                port: 8080,
                base_path: String::new()
            }
        );
        assert_eq!(
            parse_loopback_url("http://localhost:18080/api/").unwrap(),
            Endpoint {
                host: "localhost".into(),
                port: 18080,
                base_path: "/api".into()
            }
        );
        assert!(parse_loopback_url("https://127.0.0.1:8080").is_err());
        assert!(parse_loopback_url("http://example.com:8080").is_err());
        assert!(parse_loopback_url("http://10.0.0.2:8080").is_err());
    }

    #[test]
    fn maps_every_legal_action_shape_to_protocol_v1() {
        let mut warnings = Vec::new();
        let mut warn = |message: &str| warnings.push(message.to_string());

        let facing_bet = LegalActions {
            to_call: 100,
            can_fold: true,
            can_check: false,
            can_call: true,
            min_raise_to: Some(200),
            max_raise_to: Some(1000),
        };
        let check_allowed = LegalActions {
            to_call: 0,
            can_fold: true,
            can_check: true,
            can_call: false,
            min_raise_to: Some(100),
            max_raise_to: Some(1000),
        };

        let fold = map_server_response(
            &prepared(facing_bet, 100, 0),
            &json!({"action": {"type": "fold", "added": 0, "all_in": false}}),
            &mut warn,
        )
        .unwrap();
        assert_eq!(fold, ProtocolAction { kind: "fold", total: None });

        let check = map_server_response(
            &prepared(check_allowed, 0, 0),
            &json!({"action": {"type": "check", "added": 0, "all_in": false}}),
            &mut warn,
        )
        .unwrap();
        assert_eq!(check, ProtocolAction { kind: "check", total: None });

        let call = map_server_response(
            &prepared(facing_bet, 100, 0),
            &json!({"action": {"type": "call", "to": 100, "added": 100, "all_in": false}}),
            &mut warn,
        )
        .unwrap();
        assert_eq!(call, ProtocolAction { kind: "call", total: None });

        let bet = map_server_response(
            &prepared(check_allowed, 0, 0),
            &json!({"action": {"type": "raise", "to": 300, "added": 300, "all_in": false}}),
            &mut warn,
        )
        .unwrap();
        assert_eq!(bet, ProtocolAction { kind: "bet", total: Some(300) });

        let raise_to = map_server_response(
            &prepared(facing_bet, 100, 0),
            &json!({"action": {"type": "raise", "to": 600, "added": 600, "all_in": false}}),
            &mut warn,
        )
        .unwrap();
        assert_eq!(
            raise_to,
            ProtocolAction {
                kind: "raise_to",
                total: Some(600)
            }
        );

        let all_in = map_server_response(
            &prepared(facing_bet, 100, 0),
            &json!({"action": {"type": "raise", "to": 1000, "added": 1000, "all_in": true}}),
            &mut warn,
        )
        .unwrap();
        assert_eq!(all_in, ProtocolAction { kind: "all_in", total: None });

        assert!(warnings.is_empty());
    }

    #[test]
    fn clamps_raise_bounds_and_falls_back_only_to_legal_actions() {
        let mut warnings = Vec::new();
        {
            let mut warn = |message: &str| warnings.push(message.to_string());
            let legal = LegalActions {
                to_call: 100,
                can_fold: true,
                can_check: false,
                can_call: true,
                min_raise_to: Some(250),
                max_raise_to: Some(1000),
            };
            let low = map_server_response(
                &prepared(legal, 100, 0),
                &json!({"action": {"type": "raise", "to": 101, "added": 101, "all_in": false}}),
                &mut warn,
            )
            .unwrap();
            assert_eq!(
                low,
                ProtocolAction {
                    kind: "raise_to",
                    total: Some(250)
                }
            );
            let high = map_server_response(
                &prepared(legal, 100, 0),
                &json!({"action": {"type": "raise", "to": 5000, "added": 5000, "all_in": false}}),
                &mut warn,
            )
            .unwrap();
            assert_eq!(high, ProtocolAction { kind: "all_in", total: None });

            let no_raise = LegalActions {
                to_call: 100,
                can_fold: true,
                can_check: false,
                can_call: true,
                min_raise_to: None,
                max_raise_to: None,
            };
            let fallback = map_server_response(
                &prepared(no_raise, 100, 0),
                &json!({"action": {"type": "raise", "to": 300, "added": 300, "all_in": false}}),
                &mut warn,
            )
            .unwrap();
            assert_eq!(fallback, ProtocolAction { kind: "call", total: None });
        }
        assert_eq!(warnings.len(), 3);
    }

    #[test]
    fn decodes_content_length_and_chunked_responses() {
        let (status, body) =
            parse_http_response(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").unwrap();
        assert_eq!((status, body), (200, b"{}".to_vec()));
        let (status, body) =
            parse_http_response(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n")
                .unwrap();
        assert_eq!((status, body), (200, b"{}".to_vec()));
    }
}
