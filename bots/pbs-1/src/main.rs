use pbs_1::{Config, PbsBot};
use serde_json::Value;
use std::io::{self, BufRead, Write};

fn respond(bot: &mut PbsBot, line: &str, line_number: usize) -> Result<Value, String> {
    let request: Value = serde_json::from_str(line)
        .map_err(|error| format!("request line {line_number}: invalid JSON: {error}"))?;
    bot.respond(&request)
        .map_err(|error| format!("request line {line_number}: {error}"))
}

fn main() -> io::Result<()> {
    let config = Config::from_env().map_err(|error| {
        eprintln!("pbs-1: configuration error: {error}");
        io::Error::new(io::ErrorKind::InvalidInput, error)
    })?;
    if config.debug {
        eprintln!(
            "pbs-1: seed={} exploit={:.2} search_ms={} deterministic={}",
            config.seed, config.exploit, config.search_ms, config.deterministic
        );
    }
    let mut bot = PbsBot::new(config);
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
                eprintln!("pbs-1: {error}");
                return Err(io::Error::new(io::ErrorKind::InvalidData, error));
            }
        };
        serde_json::to_writer(&mut stdout, &response)?;
        stdout.write_all(b"\n")?;
        stdout.flush()?;
    }
    Ok(())
}
