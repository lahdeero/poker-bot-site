//! Protocol v1 request parsing and action encoding.
//!
//! Only the acting player's own hole cards are read from the observation.
//! Opponent `hole_cards` fields are deliberately ignored, even if a malformed
//! or hostile request were to include them.

use poker_core::{Card, Rank, Street, Suit};
use serde_json::{json, Value};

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
            DecisionAction::Bet { total } => {
                json!({ "kind": "bet", "total": total.to_string() })
            }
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
}

#[derive(Clone, Debug)]
pub struct ParsedRequest {
    pub request_id: String,
    pub observation: Observation,
}

pub fn parse_card(code: &str) -> Result<Card, String> {
    let bytes = code.as_bytes();
    if bytes.len() != 2 {
        return Err(format!("invalid card code: {code:?}"));
    }
    let rank = match bytes[0] as char {
        '2' => Rank::Two,
        '3' => Rank::Three,
        '4' => Rank::Four,
        '5' => Rank::Five,
        '6' => Rank::Six,
        '7' => Rank::Seven,
        '8' => Rank::Eight,
        '9' => Rank::Nine,
        'T' => Rank::Ten,
        'J' => Rank::Jack,
        'Q' => Rank::Queen,
        'K' => Rank::King,
        'A' => Rank::Ace,
        other => return Err(format!("invalid card rank: {other:?}")),
    };
    let suit = match bytes[1] as char {
        'c' => Suit::Clubs,
        'd' => Suit::Diamonds,
        'h' => Suit::Hearts,
        's' => Suit::Spades,
        other => return Err(format!("invalid card suit: {other:?}")),
    };
    Ok(Card::new(rank, suit))
}

pub fn card_code(card: Card) -> String {
    let rank = match card.rank {
        Rank::Two => '2',
        Rank::Three => '3',
        Rank::Four => '4',
        Rank::Five => '5',
        Rank::Six => '6',
        Rank::Seven => '7',
        Rank::Eight => '8',
        Rank::Nine => '9',
        Rank::Ten => 'T',
        Rank::Jack => 'J',
        Rank::Queen => 'Q',
        Rank::King => 'K',
        Rank::Ace => 'A',
    };
    let suit = match card.suit {
        Suit::Clubs => 'c',
        Suit::Diamonds => 'd',
        Suit::Hearts => 'h',
        Suit::Spades => 's',
    };
    format!("{rank}{suit}")
}

fn required_string<'a>(object: &'a Value, key: &str, context: &str) -> Result<&'a str, String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{context}.{key} must be a string"))
}

fn required_u64_string(object: &Value, key: &str, context: &str) -> Result<u64, String> {
    let raw = required_string(object, key, context)?;
    raw.parse::<u64>()
        .map_err(|_| format!("{context}.{key} must be a decimal unsigned integer string"))
}

fn optional_u64_string(object: &Value, key: &str, context: &str) -> Result<Option<u64>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => raw
            .parse::<u64>()
            .map(Some)
            .map_err(|_| format!("{context}.{key} must be a decimal unsigned integer string")),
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
    for (index, raw) in array.iter().enumerate() {
        let context = format!("observation.players[{index}]");
        let id = required_string(raw, "id", &context)?.to_string();
        let seat = raw
            .get("seat")
            .and_then(Value::as_u64)
            .and_then(|value| u16::try_from(value).ok())
            .ok_or_else(|| format!("{context}.seat must be an integer in 0..=65535"))?;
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
            let first = cards[0]
                .as_str()
                .ok_or_else(|| format!("{context}.hole_cards[0] must be a card code"))?;
            let second = cards[1]
                .as_str()
                .ok_or_else(|| format!("{context}.hole_cards[1] must be a card code"))?;
            hole_cards = Some([parse_card(first)?, parse_card(second)?]);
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
    Ok(LegalActions {
        to_call: required_u64_string(legal, "to_call", context)?,
        can_fold: required_bool(legal, "can_fold", context)?,
        can_check: required_bool(legal, "can_check", context)?,
        can_call: required_bool(legal, "can_call", context)?,
        min_raise_to: optional_u64_string(legal, "min_raise_to", context)?,
        max_raise_to: optional_u64_string(legal, "max_raise_to", context)?,
    })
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
    for (index, raw) in board_array.iter().enumerate() {
        let code = raw
            .as_str()
            .ok_or_else(|| format!("observation.board[{index}] must be a card code"))?;
        board.push(parse_card(code)?);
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
    let (players, own_index, own_hole_cards) = parse_players(observation, &player_id)?;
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
        } else if let Some(number) = self.hand_number {
            format!("{game}:{number}")
        } else {
            String::from(":unknown")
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
