//! Strict Protocol v1 request parsing, validation, and response encoding.
//!
//! Only the acting player's own hole cards are read from the observation.
//! Opponent `hole_cards` fields are deliberately ignored, even if present.

use poker_core::{Card, Street};
use serde_json::{json, Value};
use std::collections::HashSet;

use crate::card::{card_id, parse_card_code};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecisionAction {
    Fold,
    Check,
    Call,
    Bet { total: u64 },
    RaiseTo { total: u64 },
    AllIn,
}

impl DecisionAction {
    pub fn to_json(self) -> Value {
        match self {
            DecisionAction::Fold => json!({ "kind": "fold" }),
            DecisionAction::Check => json!({ "kind": "check" }),
            DecisionAction::Call => json!({ "kind": "call" }),
            DecisionAction::Bet { total } => json!({ "kind": "bet", "total": total.to_string() }),
            DecisionAction::RaiseTo { total } => {
                json!({ "kind": "raise_to", "total": total.to_string() })
            }
            DecisionAction::AllIn => json!({ "kind": "all_in" }),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            DecisionAction::Fold => "fold",
            DecisionAction::Check => "check",
            DecisionAction::Call => "call",
            DecisionAction::Bet { .. } => "bet",
            DecisionAction::RaiseTo { .. } => "raise_to",
            DecisionAction::AllIn => "all_in",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerObs {
    pub id: String,
    pub seat: u16,
    pub stack: u64,
    pub street_contribution: u64,
    pub total_contribution: u64,
    pub folded: bool,
    pub all_in: bool,
    /// Populated only for the acting player.
    pub hole_cards: Option<[Card; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalActions {
    pub to_call: u64,
    pub can_fold: bool,
    pub can_check: bool,
    pub can_call: bool,
    pub min_raise_to: Option<u64>,
    pub max_raise_to: Option<u64>,
}

impl LegalActions {
    pub fn can_raise(&self) -> bool {
        self.min_raise_to.is_some() && self.max_raise_to.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicStack {
    pub player_id: String,
    pub seat: u16,
    pub stack: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    pub fn is_aggressive(self) -> bool {
        matches!(self, Self::Bet | Self::RaiseTo | Self::AllIn)
    }

    pub fn is_blind(self) -> bool {
        matches!(self, Self::PostSmallBlind | Self::PostBigBlind)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicAction {
    pub street: Street,
    pub player_id: String,
    pub kind: PublicActionKind,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandContext {
    pub hand_number: u64,
    pub hand_id: String,
    pub button_player_id: String,
    pub small_blind: u64,
    pub big_blind: u64,
    pub starting_stacks: Vec<PublicStack>,
    pub actions: Vec<PublicAction>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Award {
    pub amount: u64,
    pub winners: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviousHand {
    pub hand_number: u64,
    pub hand_id: String,
    pub button_player_id: String,
    pub small_blind: u64,
    pub big_blind: u64,
    pub starting_stacks: Vec<PublicStack>,
    pub board: Vec<Card>,
    pub actions: Vec<PublicAction>,
    pub awards: Vec<Award>,
    pub final_stacks: Vec<PublicStack>,
}

#[derive(Clone, Debug)]
pub struct Observation {
    pub game_id: Option<String>,
    pub hand_id: Option<String>,
    pub hand_number: Option<u64>,
    pub player_id: String,
    pub street: Street,
    pub board: Vec<Card>,
    pub pot: u64,
    pub actor: Option<String>,
    pub players: Vec<PlayerObs>,
    pub legal: LegalActions,
    pub own_index: usize,
    pub own_hole_cards: [Card; 2],
    pub own_hole_ids: [u8; 2],
    pub board_ids: Vec<u8>,
    pub hand: Option<HandContext>,
    pub previous_hands: Vec<PreviousHand>,
}

#[derive(Clone, Debug)]
pub struct ParsedRequest {
    pub request_id: String,
    pub observation: Observation,
}

fn required_string<'a>(object: &'a Value, key: &str, context: &str) -> Result<&'a str, String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{context}.{key} must be a string"))
}

fn required_u64_string(object: &Value, key: &str, context: &str) -> Result<u64, String> {
    let raw = required_string(object, key, context)?;
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!(
            "{context}.{key} must be a decimal unsigned integer string"
        ));
    }
    raw.parse::<u64>()
        .map_err(|_| format!("{context}.{key} must fit an unsigned 64-bit integer"))
}

fn optional_u64_string(object: &Value, key: &str, context: &str) -> Result<Option<u64>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => {
            if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(format!(
                    "{context}.{key} must be a decimal unsigned integer string"
                ));
            }
            raw.parse::<u64>()
                .map(Some)
                .map_err(|_| format!("{context}.{key} must fit an unsigned 64-bit integer"))
        }
        Some(_) => Err(format!("{context}.{key} must be a string or null")),
    }
}

fn required_bool(object: &Value, key: &str, context: &str) -> Result<bool, String> {
    object
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("{context}.{key} must be a boolean"))
}

fn parse_street(value: &str) -> Result<Street, String> {
    match value {
        "preflop" => Ok(Street::Preflop),
        "flop" => Ok(Street::Flop),
        "turn" => Ok(Street::Turn),
        "river" => Ok(Street::River),
        other => Err(format!("unsupported observation street: {other:?}")),
    }
}

fn parse_card_field(value: &Value, context: &str) -> Result<Card, String> {
    let code = value
        .as_str()
        .ok_or_else(|| format!("{context} must be a card code"))?;
    parse_card_code(code)
}

fn parse_public_action(raw: &Value, context: &str) -> Result<PublicAction, String> {
    let street_str = required_string(raw, "street", context)?;
    let street = parse_street(street_str)?;
    let player_id = required_string(raw, "player_id", context)?.to_string();
    let kind_str = required_string(raw, "kind", context)?;
    let kind = match kind_str {
        "post_small_blind" => PublicActionKind::PostSmallBlind,
        "post_big_blind" => PublicActionKind::PostBigBlind,
        "fold" => PublicActionKind::Fold,
        "check" => PublicActionKind::Check,
        "call" => PublicActionKind::Call,
        "bet" => PublicActionKind::Bet,
        "raise_to" => PublicActionKind::RaiseTo,
        "all_in" => PublicActionKind::AllIn,
        other => return Err(format!("{context}.kind has unsupported value {other:?}")),
    };
    let total = required_u64_string(raw, "total", context)?;
    Ok(PublicAction {
        street,
        player_id,
        kind,
        total,
    })
}

fn parse_stacks(raw: &Value, context: &str) -> Result<Vec<PublicStack>, String> {
    let array = raw
        .as_array()
        .ok_or_else(|| format!("{context} must be an array"))?;
    let mut stacks = Vec::with_capacity(array.len());
    let mut ids = HashSet::new();
    let mut seats = HashSet::new();
    for (index, item) in array.iter().enumerate() {
        let item_ctx = format!("{context}[{index}]");
        let player_id = required_string(item, "player_id", &item_ctx)?.to_string();
        let seat = item
            .get("seat")
            .and_then(Value::as_u64)
            .and_then(|value| u16::try_from(value).ok())
            .ok_or_else(|| format!("{item_ctx}.seat must be an integer in 0..=65535"))?;
        let stack = required_u64_string(item, "stack", &item_ctx)?;
        if !ids.insert(player_id.clone()) {
            return Err(format!(
                "{context} contains duplicate player_id {player_id}"
            ));
        }
        if !seats.insert(seat) {
            return Err(format!("{context} contains duplicate seat {seat}"));
        }
        stacks.push(PublicStack {
            player_id,
            seat,
            stack,
        });
    }
    stacks.sort_by_key(|stack| stack.seat);
    Ok(stacks)
}

fn parse_actions(raw: &Value, context: &str) -> Result<Vec<PublicAction>, String> {
    let array = raw
        .as_array()
        .ok_or_else(|| format!("{context} must be an array"))?;
    let mut actions = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        actions.push(parse_public_action(item, &format!("{context}[{index}]"))?);
    }
    Ok(actions)
}

fn parse_hand_context(raw: &Value) -> Result<HandContext, String> {
    if !raw.is_object() {
        return Err("hand must be an object".into());
    }
    let hand_number = required_u64_string(raw, "hand_number", "hand")?;
    let hand_id = required_string(raw, "hand_id", "hand")?.to_string();
    let button_player_id = required_string(raw, "button_player_id", "hand")?.to_string();
    let small_blind = required_u64_string(raw, "small_blind", "hand")?;
    let big_blind = required_u64_string(raw, "big_blind", "hand")?;
    let starting_stacks_raw = raw
        .get("starting_stacks")
        .ok_or("missing hand.starting_stacks")?;
    let starting_stacks = parse_stacks(starting_stacks_raw, "hand.starting_stacks")?;
    let actions_raw = raw.get("actions").ok_or("missing hand.actions")?;
    let actions = parse_actions(actions_raw, "hand.actions")?;
    if !starting_stacks
        .iter()
        .any(|stack| stack.player_id == button_player_id)
    {
        return Err("hand.button_player_id must reference a player in starting_stacks".into());
    }
    Ok(HandContext {
        hand_number,
        hand_id,
        button_player_id,
        small_blind,
        big_blind,
        starting_stacks,
        actions,
    })
}

fn parse_previous_hand(raw: &Value, index: usize) -> Result<PreviousHand, String> {
    let context = format!("previous_hands[{index}]");
    if !raw.is_object() {
        return Err(format!("{context} must be an object"));
    }
    let hand_number = required_u64_string(raw, "hand_number", &context)?;
    let hand_id = required_string(raw, "hand_id", &context)?.to_string();
    let button_player_id = required_string(raw, "button_player_id", &context)?.to_string();
    let small_blind = required_u64_string(raw, "small_blind", &context)?;
    let big_blind = required_u64_string(raw, "big_blind", &context)?;
    let starting_stacks = parse_stacks(
        raw.get("starting_stacks")
            .ok_or_else(|| format!("missing {context}.starting_stacks"))?,
        &format!("{context}.starting_stacks"),
    )?;
    let board_array = raw
        .get("board")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{context}.board must be an array"))?;
    if board_array.len() > 5 {
        return Err(format!("{context}.board must contain at most five cards"));
    }
    let mut board = Vec::with_capacity(board_array.len());
    let mut seen_cards = HashSet::new();
    for (card_index, card_value) in board_array.iter().enumerate() {
        let card = parse_card_field(card_value, &format!("{context}.board[{card_index}]"))?;
        if !seen_cards.insert(card_id(card)) {
            return Err(format!("{context}.board contains duplicate cards"));
        }
        board.push(card);
    }
    let actions = parse_actions(
        raw.get("actions")
            .ok_or_else(|| format!("missing {context}.actions"))?,
        &format!("{context}.actions"),
    )?;
    let awards_array = raw
        .get("awards")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{context}.awards must be an array"))?;
    let mut awards = Vec::with_capacity(awards_array.len());
    for (award_index, award) in awards_array.iter().enumerate() {
        let award_ctx = format!("{context}.awards[{award_index}]");
        let amount = required_u64_string(award, "amount", &award_ctx)?;
        let winners_array = award
            .get("winners")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{award_ctx}.winners must be an array"))?;
        if winners_array.is_empty() {
            return Err(format!("{award_ctx}.winners must not be empty"));
        }
        let mut winners = Vec::with_capacity(winners_array.len());
        for (winner_index, winner) in winners_array.iter().enumerate() {
            winners.push(
                winner
                    .as_str()
                    .ok_or_else(|| {
                        format!("{award_ctx}.winners[{winner_index}] must be a player ID string")
                    })?
                    .to_string(),
            );
        }
        awards.push(Award { amount, winners });
    }
    let final_stacks = parse_stacks(
        raw.get("final_stacks")
            .ok_or_else(|| format!("missing {context}.final_stacks"))?,
        &format!("{context}.final_stacks"),
    )?;
    Ok(PreviousHand {
        hand_number,
        hand_id,
        button_player_id,
        small_blind,
        big_blind,
        starting_stacks,
        board,
        actions,
        awards,
        final_stacks,
    })
}

fn parse_players(
    observation: &Value,
    own_id: &str,
) -> Result<(Vec<PlayerObs>, usize, [Card; 2]), String> {
    let array = observation
        .get("players")
        .and_then(Value::as_array)
        .ok_or("observation.players must be an array")?;
    if array.len() < 2 {
        return Err("observation.players must contain at least two players".into());
    }
    let mut players = Vec::with_capacity(array.len());
    let mut own_index = None;
    let mut own_cards = None;
    let mut seen_ids = HashSet::new();
    let mut seen_seats = HashSet::new();
    for (index, raw) in array.iter().enumerate() {
        let context = format!("observation.players[{index}]");
        let id = required_string(raw, "id", &context)?.to_string();
        if !seen_ids.insert(id.clone()) {
            return Err(format!("duplicate player id in observation.players: {id}"));
        }
        let seat = raw
            .get("seat")
            .and_then(Value::as_u64)
            .and_then(|value| u16::try_from(value).ok())
            .ok_or_else(|| format!("{context}.seat must be an integer in 0..=65535"))?;
        if !seen_seats.insert(seat) {
            return Err(format!("duplicate seat in observation.players: {seat}"));
        }
        let stack = required_u64_string(raw, "stack", &context)?;
        let street_contribution = required_u64_string(raw, "street_contribution", &context)?;
        let total_contribution = required_u64_string(raw, "total_contribution", &context)?;
        let folded = required_bool(raw, "folded", &context)?;
        let all_in = required_bool(raw, "all_in", &context)?;
        let mut hole_cards = None;
        if id == own_id {
            let cards = raw
                .get("hole_cards")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    format!("{context}.hole_cards must contain the acting player's two cards")
                })?;
            if cards.len() != 2 {
                return Err(format!(
                    "{context}.hole_cards must contain exactly two cards"
                ));
            }
            let first = parse_card_field(&cards[0], &format!("{context}.hole_cards[0]"))?;
            let second = parse_card_field(&cards[1], &format!("{context}.hole_cards[1]"))?;
            if first == second {
                return Err(format!("{context}.hole_cards contains duplicate cards"));
            }
            hole_cards = Some([first, second]);
            own_index = Some(index);
            own_cards = hole_cards;
        }
        players.push(PlayerObs {
            id,
            seat,
            stack,
            street_contribution,
            total_contribution,
            folded,
            all_in,
            hole_cards,
        });
    }
    let own_index = own_index
        .ok_or("observation.players does not contain a player matching request.player_id")?;
    let own_cards = own_cards.ok_or("acting player's hole cards are missing")?;
    Ok((players, own_index, own_cards))
}

fn parse_legal(observation: &Value) -> Result<LegalActions, String> {
    let legal = observation
        .get("legal_actions")
        .ok_or("missing observation.legal_actions")?;
    let context = "observation.legal_actions";
    let legal = LegalActions {
        to_call: required_u64_string(legal, "to_call", context)?,
        can_fold: required_bool(legal, "can_fold", context)?,
        can_check: required_bool(legal, "can_check", context)?,
        can_call: required_bool(legal, "can_call", context)?,
        min_raise_to: optional_u64_string(legal, "min_raise_to", context)?,
        max_raise_to: optional_u64_string(legal, "max_raise_to", context)?,
    };
    if legal.min_raise_to.is_some() != legal.max_raise_to.is_some() {
        return Err("min_raise_to and max_raise_to must both be set or both be null".into());
    }
    if let (Some(min), Some(max)) = (legal.min_raise_to, legal.max_raise_to) {
        if min > max {
            return Err("min_raise_to must not exceed max_raise_to".into());
        }
    }
    Ok(legal)
}

pub fn parse_request(request: &Value) -> Result<ParsedRequest, String> {
    let version = request
        .get("protocol_version")
        .and_then(Value::as_u64)
        .ok_or("missing numeric protocol_version")?;
    if version != 1 {
        return Err(format!("unsupported protocol_version: {version}"));
    }
    if request.get("type").and_then(Value::as_str) != Some("decision_request") {
        return Err("type must be decision_request".into());
    }
    let request_id = required_string(request, "request_id", "request")?.to_string();
    let player_id = required_string(request, "player_id", "request")?.to_string();
    let observation = request
        .get("observation")
        .ok_or("missing observation object")?;
    if !observation.is_object() {
        return Err("observation must be an object".into());
    }
    let street = parse_street(required_string(observation, "street", "observation")?)?;
    let board_array = observation
        .get("board")
        .and_then(Value::as_array)
        .ok_or("observation.board must be an array")?;
    let mut board = Vec::with_capacity(board_array.len());
    let mut seen_board = HashSet::new();
    for (index, raw) in board_array.iter().enumerate() {
        let card = parse_card_field(raw, &format!("observation.board[{index}]"))?;
        if !seen_board.insert(card_id(card)) {
            return Err("observation.board contains duplicate cards".into());
        }
        board.push(card);
    }
    let expected_board = match street {
        Street::Preflop => 0,
        Street::Flop => 3,
        Street::Turn => 4,
        Street::River => 5,
        _ => return Err("unsupported decision street".into()),
    };
    if board.len() != expected_board {
        return Err(format!(
            "board length {} does not match observation.street",
            board.len()
        ));
    }
    let pot = required_u64_string(observation, "pot", "observation")?;
    let actor = match observation.get("actor") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return Err("observation.actor must be a string or null".into()),
    };
    if let Some(actor_id) = &actor {
        if actor_id != &player_id {
            return Err("observation.actor must match request.player_id when present".into());
        }
    }
    let (players, own_index, own_hole_cards) = parse_players(observation, &player_id)?;
    let own_hole_ids = [card_id(own_hole_cards[0]), card_id(own_hole_cards[1])];
    let board_ids: Vec<u8> = board.iter().map(|card| card_id(*card)).collect();
    for id in own_hole_ids {
        if board_ids.contains(&id) {
            return Err("acting player's hole cards must not overlap the board".into());
        }
    }
    let legal = parse_legal(observation)?;
    let game_id = request
        .get("game_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    let hand_id = request
        .get("hand_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    let hand_number = request.get("hand_number").and_then(Value::as_u64);
    let hand = match request.get("hand") {
        None | Some(Value::Null) => None,
        Some(value) => Some(parse_hand_context(value)?),
    };
    let previous_hands = match request.get("previous_hands") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => {
            if items.len() > 10 {
                return Err("previous_hands must contain at most 10 hands".into());
            }
            let mut hands = Vec::with_capacity(items.len());
            for (index, item) in items.iter().enumerate() {
                hands.push(parse_previous_hand(item, index)?);
            }
            hands
        }
        Some(_) => return Err("previous_hands must be an array when present".into()),
    };
    Ok(ParsedRequest {
        request_id,
        observation: Observation {
            game_id,
            hand_id,
            hand_number,
            player_id,
            street,
            board,
            pot,
            actor,
            players,
            legal,
            own_index,
            own_hole_cards,
            own_hole_ids,
            board_ids,
            hand,
            previous_hands,
        },
    })
}

impl Observation {
    pub fn own(&self) -> &PlayerObs {
        &self.players[self.own_index]
    }

    pub fn current_bet(&self) -> u64 {
        self.players
            .iter()
            .map(|player| player.street_contribution)
            .max()
            .unwrap_or(0)
    }

    pub fn hand_key(&self) -> String {
        let game = self.game_id.as_deref().unwrap_or("");
        if let Some(hand) = &self.hand_id {
            format!("{game}:{hand}")
        } else if let Some(hand) = &self.hand {
            format!("{game}:{}", hand.hand_id)
        } else if let Some(number) = self.hand_number {
            format!("{game}:{number}")
        } else {
            String::from(":unknown")
        }
    }

    pub fn hand_id_string(&self) -> String {
        if let Some(hand) = &self.hand_id {
            hand.clone()
        } else if let Some(hand) = &self.hand {
            hand.hand_id.clone()
        } else if let Some(number) = self.hand_number {
            number.to_string()
        } else {
            "unknown".into()
        }
    }

    pub fn live_opponents(&self) -> usize {
        self.players
            .iter()
            .enumerate()
            .filter(|(index, player)| *index != self.own_index && !player.folded)
            .count()
    }

    pub fn active_opponents(&self) -> usize {
        self.players
            .iter()
            .enumerate()
            .filter(|(index, player)| *index != self.own_index && !player.folded && !player.all_in)
            .count()
    }

    pub fn live_opponent_ids(&self) -> Vec<&str> {
        self.players
            .iter()
            .enumerate()
            .filter(|(index, player)| *index != self.own_index && !player.folded)
            .map(|(_, player)| player.id.as_str())
            .collect()
    }

    pub fn validate_action(&self, action: DecisionAction) -> Result<(), String> {
        let legal = &self.legal;
        match action {
            DecisionAction::Fold => {
                if legal.can_fold {
                    Ok(())
                } else {
                    Err("fold is not legal in this observation".into())
                }
            }
            DecisionAction::Check => {
                if legal.can_check {
                    Ok(())
                } else {
                    Err("check is not legal in this observation".into())
                }
            }
            DecisionAction::Call => {
                if legal.can_call {
                    Ok(())
                } else {
                    Err("call is not legal in this observation".into())
                }
            }
            DecisionAction::Bet { total } => {
                if self.current_bet() != 0 {
                    return Err("bet is only legal when there is no outstanding bet".into());
                }
                validate_raise_total(legal, total)
            }
            DecisionAction::RaiseTo { total } => {
                if self.current_bet() == 0 {
                    return Err("raise_to is only legal facing an outstanding bet".into());
                }
                validate_raise_total(legal, total)
            }
            DecisionAction::AllIn => {
                let own = self.own();
                let max = own.street_contribution.saturating_add(own.stack);
                if max > self.current_bet() {
                    Ok(())
                } else {
                    Err("all_in is not legal when the player cannot exceed the current bet".into())
                }
            }
        }
    }

    pub fn decision_response(&self, request_id: &str, action: DecisionAction) -> Value {
        json!({
            "protocol_version": 1,
            "type": "decision",
            "request_id": request_id,
            "action": action.to_json()
        })
    }
}

fn validate_raise_total(legal: &LegalActions, total: u64) -> Result<(), String> {
    let min = legal
        .min_raise_to
        .ok_or("no bet or raise is legal in this observation")?;
    let max = legal
        .max_raise_to
        .ok_or("no bet or raise is legal in this observation")?;
    if total < min || total > max {
        return Err(format!(
            "bet/raise total {total} is outside legal bounds {min}..={max}"
        ));
    }
    Ok(())
}
