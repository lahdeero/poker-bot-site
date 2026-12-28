use pbs_1::protocol::{parse_request, DecisionAction};
use pbs_1::{Config, PbsBot};
use serde_json::{json, Value};

fn starting_stacks() -> Value {
    json!([
        {"player_id":"101","seat":1,"stack":"10000"},
        {"player_id":"102","seat":2,"stack":"10000"}
    ])
}

fn previous_threebet_hand(number: u32) -> Value {
    json!({
        "hand_number": number.to_string(),
        "hand_id": (1000 + number).to_string(),
        "button_player_id": "101",
        "small_blind": "50",
        "big_blind": "100",
        "starting_stacks": starting_stacks(),
        "board": [],
        "actions": [
            {"street":"preflop","player_id":"101","kind":"post_small_blind","total":"50"},
            {"street":"preflop","player_id":"102","kind":"post_big_blind","total":"100"},
            {"street":"preflop","player_id":"101","kind":"raise_to","total":"200"},
            {"street":"preflop","player_id":"102","kind":"raise_to","total":"600"},
            {"street":"preflop","player_id":"101","kind":"fold","total":"200"}
        ],
        "awards": [{"amount":"800","winners":["102"]}],
        "final_stacks": [
            {"player_id":"101","seat":1,"stack":"9800"},
            {"player_id":"102","seat":2,"stack":"10200"}
        ]
    })
}

fn facing_threebet_request(previous_hands: Vec<Value>) -> Value {
    let mut request = json!({
        "protocol_version": 1,
        "type": "decision_request",
        "request_id": "threebet-defense",
        "game_id": "77",
        "hand_id": "2001",
        "player_id": "101",
        "hand": {
            "hand_number": "2001",
            "hand_id": "2001",
            "button_player_id": "101",
            "small_blind": "50",
            "big_blind": "100",
            "starting_stacks": starting_stacks(),
            "actions": [
                {"street":"preflop","player_id":"101","kind":"post_small_blind","total":"50"},
                {"street":"preflop","player_id":"102","kind":"post_big_blind","total":"100"},
                {"street":"preflop","player_id":"101","kind":"raise_to","total":"200"},
                {"street":"preflop","player_id":"102","kind":"raise_to","total":"600"}
            ]
        },
        "observation": {
            "street":"preflop",
            "board": [],
            "pot": "800",
            "actor": "101",
            "players": [
                {"id":"101","seat":1,"stack":"9800","street_contribution":"200","total_contribution":"200","folded":false,"all_in":false,"hole_cards":["Qh","Td"]},
                {"id":"102","seat":2,"stack":"9400","street_contribution":"600","total_contribution":"600","folded":false,"all_in":false,"hole_cards":null}
            ],
            "legal_actions": {
                "to_call":"400","can_fold":true,"can_check":false,"can_call":true,
                "min_raise_to":"1000","max_raise_to":"10000"
            }
        }
    });
    if !previous_hands.is_empty() {
        request["previous_hands"] = Value::Array(previous_hands);
    }
    request
}

#[test]
fn frequent_threebettor_widens_heads_up_defense() {
    let config = Config {
        deterministic: true,
        ..Default::default()
    };
    let without = parse_request(&facing_threebet_request(vec![])).unwrap();
    let mut bot_without = PbsBot::new(config.clone());
    let action_without = bot_without.decide(&without.observation).unwrap();
    without.observation.validate_action(action_without).unwrap();

    let previous: Vec<Value> = (1..=6).map(previous_threebet_hand).collect();
    let with = parse_request(&facing_threebet_request(previous)).unwrap();
    let mut bot_with = PbsBot::new(config);
    let action_with = bot_with.decide(&with.observation).unwrap();
    with.observation.validate_action(action_with).unwrap();

    assert!(
        matches!(
            action_with,
            DecisionAction::Call | DecisionAction::RaiseTo { .. } | DecisionAction::AllIn
        ),
        "wide defense should continue against a light 3-bettor, got {action_with:?}"
    );
    assert!(
        bot_with.model().profile("102").threebet_frequency()
            > bot_without.model().profile("102").threebet_frequency()
    );
}

#[test]
fn short_stack_call_remains_legal() {
    let mut request = facing_threebet_request(vec![]);
    let own_id = request["player_id"].clone();
    for player in request["observation"]["players"].as_array_mut().unwrap() {
        if player["id"] == own_id {
            player["stack"] = json!("50");
            player["street_contribution"] = json!("1");
            player["total_contribution"] = json!("1");
            player["hole_cards"] = json!(["As", "Ah"]);
        }
    }
    request["observation"]["legal_actions"] = json!({
        "to_call":"5","can_fold":true,"can_check":false,"can_call":true,
        "min_raise_to":null,"max_raise_to":null
    });
    let parsed = parse_request(&request).unwrap();
    let mut bot = PbsBot::new(Config {
        deterministic: true,
        ..Default::default()
    });
    let action = bot.decide(&parsed.observation).unwrap();
    parsed.observation.validate_action(action).unwrap();
    assert!(matches!(
        action,
        DecisionAction::Call | DecisionAction::Fold
    ));
}

#[test]
fn trash_folds_flop_against_bet() {
    let request = json!({
        "protocol_version": 1,
        "type": "decision_request",
        "request_id": "flop-fold",
        "game_id": "88",
        "hand_id": "3001",
        "player_id": "101",
        "hand": {
            "hand_number": "3001",
            "hand_id": "3001",
            "button_player_id": "101",
            "small_blind": "50",
            "big_blind": "100",
            "starting_stacks": starting_stacks(),
            "actions": [
                {"street":"preflop","player_id":"101","kind":"post_small_blind","total":"50"},
                {"street":"preflop","player_id":"102","kind":"post_big_blind","total":"100"},
                {"street":"preflop","player_id":"101","kind":"call","total":"100"},
                {"street":"preflop","player_id":"102","kind":"check","total":"100"},
                {"street":"flop","player_id":"102","kind":"bet","total":"200"}
            ]
        },
        "observation": {
            "street":"flop",
            "board": ["As","Kd","Qc"],
            "pot": "400",
            "actor": "101",
            "players": [
                {"id":"101","seat":1,"stack":"9900","street_contribution":"0","total_contribution":"100","folded":false,"all_in":false,"hole_cards":["7c","2d"]},
                {"id":"102","seat":2,"stack":"9700","street_contribution":"200","total_contribution":"300","folded":false,"all_in":false,"hole_cards":null}
            ],
            "legal_actions": {
                "to_call":"200","can_fold":true,"can_check":false,"can_call":true,
                "min_raise_to":"300","max_raise_to":"9900"
            }
        }
    });
    let parsed = parse_request(&request).unwrap();
    let mut bot = PbsBot::new(Config {
        deterministic: true,
        ..Default::default()
    });
    let action = bot.decide(&parsed.observation).unwrap();
    parsed.observation.validate_action(action).unwrap();
    assert_eq!(action, DecisionAction::Fold);
}

#[test]
fn river_air_does_not_bluff_raise_an_unknown_aggressor() {
    let request = json!({
        "protocol_version": 1,
        "type": "decision_request",
        "request_id": "river-fold",
        "game_id": "99",
        "hand_id": "4001",
        "player_id": "101",
        "hand": {
            "hand_number": "4001",
            "hand_id": "4001",
            "button_player_id": "101",
            "small_blind": "50",
            "big_blind": "100",
            "starting_stacks": starting_stacks(),
            "actions": [
                {"street":"preflop","player_id":"101","kind":"post_small_blind","total":"50"},
                {"street":"preflop","player_id":"102","kind":"post_big_blind","total":"100"},
                {"street":"preflop","player_id":"101","kind":"call","total":"100"},
                {"street":"preflop","player_id":"102","kind":"check","total":"100"},
                {"street":"flop","player_id":"102","kind":"check","total":"0"},
                {"street":"flop","player_id":"101","kind":"check","total":"0"},
                {"street":"turn","player_id":"102","kind":"check","total":"0"},
                {"street":"turn","player_id":"101","kind":"check","total":"0"},
                {"street":"river","player_id":"101","kind":"check","total":"0"},
                {"street":"river","player_id":"102","kind":"bet","total":"200"}
            ]
        },
        "observation": {
            "street":"river",
            "board": ["2c","7d","9h","Js","Qd"],
            "pot": "400",
            "actor": "101",
            "players": [
                {"id":"101","seat":1,"stack":"9900","street_contribution":"0","total_contribution":"100","folded":false,"all_in":false,"hole_cards":["5c","3d"]},
                {"id":"102","seat":2,"stack":"9700","street_contribution":"200","total_contribution":"300","folded":false,"all_in":false,"hole_cards":null}
            ],
            "legal_actions": {
                "to_call":"200","can_fold":true,"can_check":false,"can_call":true,
                "min_raise_to":"400","max_raise_to":"9900"
            }
        }
    });
    let parsed = parse_request(&request).unwrap();
    let mut bot = PbsBot::new(Config {
        deterministic: true,
        ..Default::default()
    });
    let action = bot.decide(&parsed.observation).unwrap();
    parsed.observation.validate_action(action).unwrap();
    assert_eq!(action, DecisionAction::Fold);
}

#[test]
fn embedded_cfr_blueprint_artifact_is_valid_and_playable() {
    let blueprint =
        pbs_1::blueprint::PreflopBlueprint::load(None).expect("embedded blueprint loads");
    assert_eq!(blueprint.version, 1);
    assert!(blueprint.iterations > 0);
    for node in [
        pbs_1::blueprint::NODE_SB_OPEN,
        pbs_1::blueprint::NODE_BB_VS_LIMP,
        pbs_1::blueprint::NODE_BB_VS_RAISE,
        pbs_1::blueprint::NODE_SB_VS_3BET,
        pbs_1::blueprint::NODE_BB_VS_4BET,
    ] {
        let probabilities = blueprint.probabilities(node, 12).expect("node entry");
        assert_eq!(probabilities.len() >= 2, true);
        let sum: f64 = probabilities.iter().sum();
        assert!((sum - 1.0).abs() < 1e-6, "{node} sum={sum}");
    }
    let config = Config {
        deterministic: false,
        blueprint_weight: 1.0,
        ..Default::default()
    };
    let parsed = parse_request(&facing_threebet_request(vec![])).unwrap();
    let mut bot = PbsBot::new(config);
    let action = bot.decide(&parsed.observation).unwrap();
    parsed.observation.validate_action(action).unwrap();
}
