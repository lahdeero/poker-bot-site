use aggressive_70::config::PolicyConfig;
use aggressive_70::observation::parse_request;
use aggressive_70::policy::AggressiveBot;
use serde_json::Value;
use std::io::{self, BufRead, Write};

fn respond(bot: &mut AggressiveBot, line: &str, line_number: usize) -> Result<Value, String> {
    let request: Value = serde_json::from_str(line)
        .map_err(|error| format!("request line {line_number}: invalid JSON: {error}"))?;
    let parsed =
        parse_request(&request).map_err(|error| format!("request line {line_number}: {error}"))?;
    let action = bot
        .decide(&parsed.observation)
        .map_err(|error| format!("request line {line_number}: {error}"))?;
    Ok(parsed
        .observation
        .decision_response(&parsed.request_id, action))
}

fn main() -> io::Result<()> {
    let config = PolicyConfig::from_env().map_err(|error| {
        eprintln!("aggressive-70: configuration error: {error}");
        io::Error::new(io::ErrorKind::InvalidInput, error)
    })?;
    let mut bot = AggressiveBot::new(config);
    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for (line_number, line) in stdin.lock().lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match respond(&mut bot, &line, line_number + 1) {
            Ok(response) => response,
            Err(error) => {
                eprintln!("aggressive-70: {error}");
                return Err(io::Error::new(io::ErrorKind::InvalidData, error));
            }
        };
        serde_json::to_writer(&mut stdout, &response)?;
        stdout.write_all(b"\n")?;
        stdout.flush()?;
    }
    Ok(())
}
