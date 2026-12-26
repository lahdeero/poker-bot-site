use matcher::MAX_PREVIOUS_HANDS;
use serde_json::Value;

const SCHEMA: &str = include_str!("../../documents/protocol/protocol-v1.schema.json");
const FIXTURES: &str = include_str!("../../documents/protocol/fixtures/context-cases.json");

fn is_decimal_string(value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        !text.is_empty()
            && text.bytes().all(|byte| byte.is_ascii_digit())
            && text
                .parse::<u64>()
                .is_ok_and(|number| number.to_string() == text)
    })
}

fn is_card_code(value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        let bytes = text.as_bytes();
        bytes.len() == 2
            && matches!(bytes[0], b'2' | b'3' | b'4' | b'5' | b'6' | b'7' | b'8' | b'9' | b'T' | b'J' | b'Q' | b'K' | b'A')
            && matches!(bytes[1], b'c' | b'd' | b'h' | b's')
    })
}

fn no_private_keys(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            !map.contains_key("hole_cards")
                && !map.contains_key("ranks")
                && !map.contains_key("holes")
                && map.values().all(no_private_keys)
        }
        Value::Array(items) => items.iter().all(no_private_keys),
        _ => true,
    }
}

fn validate_stack(value: &Value, context: &str) {
    assert!(is_decimal_string(&value["player_id"]), "{context}.player_id");
    assert!(value["seat"].is_u64(), "{context}.seat");
    assert!(is_decimal_string(&value["stack"]), "{context}.stack");
    assert_eq!(value.as_object().unwrap().len(), 3, "{context} shape");
}

fn validate_action(value: &Value, context: &str) {
    assert!(
        matches!(
            value["street"].as_str(),
            Some("preflop" | "flop" | "turn" | "river")
        ),
        "{context}.street"
    );
    assert!(is_decimal_string(&value["player_id"]), "{context}.player_id");
    assert!(
        matches!(
            value["kind"].as_str(),
            Some(
                "post_small_blind"
                    | "post_big_blind"
                    | "fold"
                    | "check"
                    | "call"
                    | "bet"
                    | "raise_to"
                    | "all_in"
            )
        ),
        "{context}.kind"
    );
    assert!(is_decimal_string(&value["total"]), "{context}.total");
    assert_eq!(value.as_object().unwrap().len(), 4, "{context} shape");
}

fn validate_hand(value: &Value) {
    for key in [
        "hand_number",
        "hand_id",
        "button_player_id",
        "small_blind",
        "big_blind",
    ] {
        assert!(is_decimal_string(&value[key]), "hand.{key}");
    }
    let stacks = value["starting_stacks"].as_array().unwrap();
    assert!(!stacks.is_empty());
    for (index, stack) in stacks.iter().enumerate() {
        validate_stack(stack, &format!("hand.starting_stacks[{index}]"));
    }
    let actions = value["actions"].as_array().unwrap();
    for (index, action) in actions.iter().enumerate() {
        validate_action(action, &format!("hand.actions[{index}]"));
    }
    assert!(no_private_keys(value), "hand context must not contain private fields");
}

fn validate_previous_hand(value: &Value, index: usize) {
    let context = format!("previous_hands[{index}]");
    for key in [
        "hand_number",
        "hand_id",
        "button_player_id",
        "small_blind",
        "big_blind",
    ] {
        assert!(is_decimal_string(&value[key]), "{context}.{key}");
    }
    for (stack_index, stack) in value["starting_stacks"].as_array().unwrap().iter().enumerate() {
        validate_stack(stack, &format!("{context}.starting_stacks[{stack_index}]"));
    }
    let board = value["board"].as_array().unwrap();
    assert!(board.len() <= 5);
    assert!(board.iter().all(is_card_code), "{context}.board");
    for (action_index, action) in value["actions"].as_array().unwrap().iter().enumerate() {
        validate_action(action, &format!("{context}.actions[{action_index}]"));
    }
    let awards = value["awards"].as_array().unwrap();
    assert!(!awards.is_empty());
    for (award_index, award) in awards.iter().enumerate() {
        assert!(is_decimal_string(&award["amount"]), "{context}.awards[{award_index}].amount");
        let winners = award["winners"].as_array().unwrap();
        assert!(!winners.is_empty());
        assert!(winners.iter().all(is_decimal_string));
    }
    for (stack_index, stack) in value["final_stacks"].as_array().unwrap().iter().enumerate() {
        validate_stack(stack, &format!("{context}.final_stacks[{stack_index}]"));
    }
    assert!(no_private_keys(value), "{context} must not contain private fields");
}

#[test]
fn schema_and_context_fixtures_are_consistent_and_bounded() {
    let schema: Value = serde_json::from_str(SCHEMA).expect("schema JSON");
    assert_eq!(
        schema["$defs"]["decisionRequest"]["properties"]["previous_hands"]["maxItems"],
        Value::from(MAX_PREVIOUS_HANDS)
    );
    assert!(schema["$defs"]["handContext"].is_object());
    assert!(schema["$defs"]["previousHandSummary"].is_object());

    let fixtures: Value = serde_json::from_str(FIXTURES).expect("fixtures JSON");
    let cases = fixtures["cases"].as_array().expect("cases array");
    assert!(!cases.is_empty());

    let mut names = std::collections::HashSet::new();
    let mut action_kinds = std::collections::HashSet::new();
    let mut action_streets = std::collections::HashSet::new();
    let mut streets = std::collections::HashSet::new();
    let mut saw_hand = false;
    let mut saw_previous = false;
    let mut saw_legacy = false;
    let mut saw_all_in = false;
    let mut saw_null_raise_bound = false;
    let mut saw_multiway = false;

    for case in cases {
        let name = case["name"].as_str().expect("case name");
        assert!(names.insert(name.to_string()), "duplicate fixture {name}");
        let request = &case["request"];
        assert_eq!(request["protocol_version"], Value::from(1), "{name}");
        assert_eq!(request["type"], "decision_request", "{name}");
        assert!(request["request_id"].is_string(), "{name}");
        for key in ["game_id", "hand_id", "player_id"] {
            assert!(is_decimal_string(&request[key]), "{name}.{key}");
        }
        let expected_kind = case["expected_action"]["kind"].as_str().expect("expected action kind");
        assert!(
            matches!(expected_kind, "fold" | "check" | "call" | "bet" | "raise_to" | "all_in"),
            "{name}.expected_action.kind"
        );

        if let Some(hand) = request.get("hand") {
            saw_hand = true;
            validate_hand(hand);
        } else {
            saw_legacy = true;
            assert!(request.get("previous_hands").is_none(), "{name} legacy has no previous_hands");
        }
        if let Some(previous_hands) = request.get("previous_hands") {
            saw_previous = true;
            let previous = previous_hands.as_array().expect("previous_hands array");
            assert!(previous.len() <= MAX_PREVIOUS_HANDS, "{name} previous_hands bound");
            let mut last_number = None;
            for (index, hand) in previous.iter().enumerate() {
                validate_previous_hand(hand, index);
                let number: u64 = hand["hand_number"].as_str().unwrap().parse().unwrap();
                if let Some(last) = last_number {
                    assert!(number == last + 1, "{name} previous hands chronological");
                }
                last_number = Some(number);
                for action in hand["actions"].as_array().unwrap() {
                    action_kinds.insert(action["kind"].as_str().unwrap().to_string());
                    action_streets.insert(action["street"].as_str().unwrap().to_string());
                }
            }
        }

        let observation = &request["observation"];
        let street = observation["street"].as_str().unwrap();
        streets.insert(street.to_string());
        assert!(is_decimal_string(&observation["pot"]));
        let board = observation["board"].as_array().unwrap();
        let expected_board = match street {
            "preflop" => 0,
            "flop" => 3,
            "turn" => 4,
            "river" => 5,
            other => panic!("unexpected street {other}"),
        };
        assert_eq!(board.len(), expected_board);
        assert!(board.iter().all(is_card_code));
        let players = observation["players"].as_array().unwrap();
        assert!(players.len() >= 2);
        if players.len() >= 4 {
            saw_multiway = true;
        }
        let actor = request["player_id"].as_str().unwrap();
        let mut actor_seen = false;
        for player in players {
            assert!(is_decimal_string(&player["id"]), "{name} player id");
            assert!(is_decimal_string(&player["stack"]));
            assert!(is_decimal_string(&player["street_contribution"]));
            assert!(is_decimal_string(&player["total_contribution"]));
            assert!(player["seat"].is_u64());
            assert!(player["folded"].is_boolean());
            assert!(player["all_in"].is_boolean());
            if player["id"].as_str() == Some(actor) {
                actor_seen = true;
                let cards = player["hole_cards"].as_array().expect("actor hole cards");
                assert_eq!(cards.len(), 2);
                assert!(cards.iter().all(is_card_code));
            } else {
                assert!(
                    player.get("hole_cards").is_none() || player["hole_cards"].is_null(),
                    "{name} leaked opponent hole cards"
                );
            }
        }
        assert!(actor_seen);

        let legal = &observation["legal_actions"];
        assert!(is_decimal_string(&legal["to_call"]));
        assert!(legal["can_fold"].is_boolean());
        assert!(legal["can_check"].is_boolean());
        assert!(legal["can_call"].is_boolean());
        for key in ["min_raise_to", "max_raise_to"] {
            assert!(legal[key].is_null() || is_decimal_string(&legal[key]), "{name}.{key}");
        }
        if legal["min_raise_to"].is_null() || legal["max_raise_to"].is_null() {
            saw_null_raise_bound = true;
        }

        if let Some(hand) = request.get("hand") {
            for action in hand["actions"].as_array().unwrap() {
                let kind = action["kind"].as_str().unwrap();
                action_kinds.insert(kind.to_string());
                action_streets.insert(action["street"].as_str().unwrap().to_string());
                if kind == "all_in" {
                    saw_all_in = true;
                }
            }
        }
        if observation["street"] == "river" && request["hand"]["actions"]
            .as_array()
            .is_some_and(|actions| actions.iter().any(|action| action["kind"] == "all_in"))
        {
            saw_all_in = true;
        }
    }

    assert!(saw_hand && saw_legacy && saw_previous);
    assert!(saw_multiway && saw_all_in && saw_null_raise_bound);
    for street in ["preflop", "flop", "turn", "river"] {
        assert!(streets.contains(street), "missing observation street {street}");
        assert!(action_streets.contains(street), "missing action street {street}");
    }
    for kind in [
        "post_small_blind",
        "post_big_blind",
        "fold",
        "check",
        "call",
        "bet",
        "raise_to",
        "all_in",
    ] {
        assert!(action_kinds.contains(kind), "missing action kind {kind}");
    }
}
