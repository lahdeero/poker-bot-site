//! Small self-play driver used for local smoke tests without Matcher.

use pbs_1::protocol::parse_request;
use pbs_1::{Config, PbsBot};
use serde_json::Value;

fn main() {
    let fixtures: Value = serde_json::from_str(include_str!(
        "../../../documents/protocol/fixtures/context-cases.json"
    ))
    .expect("valid fixture JSON");
    let config = Config::default();
    for case in fixtures["cases"].as_array().expect("cases") {
        let request = &case["request"];
        let parsed = parse_request(request).expect("fixture parses");
        let mut bot = PbsBot::new(config.clone());
        let action = bot.decide(&parsed.observation).expect("decision");
        let response = parsed
            .observation
            .decision_response(&parsed.request_id, action);
        println!(
            "{}: {} {}",
            case["name"].as_str().unwrap_or("?"),
            response["action"]["kind"].as_str().unwrap_or("?"),
            response["action"]["total"].as_str().unwrap_or("")
        );
    }
}
