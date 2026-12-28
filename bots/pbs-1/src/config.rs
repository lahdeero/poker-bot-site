//! Runtime configuration. Invalid environment values fail loudly at startup.

use std::env;

#[derive(Clone, Debug)]
pub struct Config {
    /// Independent strategy/Monte Carlo seed; never derived from Matcher decks.
    pub seed: u64,
    /// When true all mixed-strategy rolls use a fixed 0.5 draw (reproducible
    /// for fixtures and debugging). Default false: mixed strategies sample.
    pub deterministic: bool,
    /// Scales bounded opponent-exploitation modifiers: 0.0 is a balanced
    /// blueprint/search bot, 1.0 is the default adaptive bot.
    pub exploit: f64,
    /// Per-decision simulation/search time budget in milliseconds.
    pub search_ms: u64,
    pub samples_flop: usize,
    pub samples_turn: usize,
    pub samples_river: usize,
    pub samples_preflop: usize,
    pub debug: bool,
    /// Optional path to a trained preflop blueprint JSON artifact.
    pub blueprint_path: Option<String>,
    /// Fraction of heads-up preflop decisions delegated to the blueprint prior.
    pub blueprint_weight: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            seed: 0x5042_5331, // "PBS1"
            deterministic: false,
            exploit: 1.0,
            search_ms: 60,
            samples_flop: 360,
            samples_turn: 460,
            samples_river: 520,
            samples_preflop: 220,
            debug: false,
            blueprint_path: None,
            blueprint_weight: 0.15,
        }
    }
}

fn parse_bool(value: &str) -> Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => Err(format!("expected a boolean value, got {other:?}")),
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let mut config = Self::default();
        if let Ok(value) = env::var("PBS1_SEED") {
            let trimmed = value.trim();
            config.seed = if let Some(hex) = trimmed.strip_prefix("0x") {
                u64::from_str_radix(hex, 16)
                    .map_err(|_| format!("PBS1_SEED invalid hex value {value:?}"))?
            } else {
                trimmed
                    .parse::<u64>()
                    .map_err(|_| format!("PBS1_SEED must be an unsigned integer, got {value:?}"))?
            };
        }
        if let Ok(value) = env::var("PBS1_DETERMINISTIC") {
            config.deterministic =
                parse_bool(&value).map_err(|error| format!("PBS1_DETERMINISTIC: {error}"))?;
        }
        if let Ok(value) = env::var("PBS1_EXPLOIT") {
            let exploit = value
                .trim()
                .parse::<f64>()
                .map_err(|_| format!("PBS1_EXPLOIT must be a number, got {value:?}"))?;
            if !exploit.is_finite() || !(0.0..=2.0).contains(&exploit) {
                return Err("PBS1_EXPLOIT must be between 0.0 and 2.0".into());
            }
            config.exploit = exploit;
        }
        if let Ok(value) = env::var("PBS1_SEARCH_MS") {
            let ms = value
                .trim()
                .parse::<u64>()
                .map_err(|_| format!("PBS1_SEARCH_MS must be an integer, got {value:?}"))?;
            if !(1..=5000).contains(&ms) {
                return Err("PBS1_SEARCH_MS must be between 1 and 5000".into());
            }
            config.search_ms = ms;
        }
        if let Ok(value) = env::var("PBS1_MC_SAMPLES") {
            let samples = value.trim().parse::<usize>().map_err(|_| {
                format!("PBS1_MC_SAMPLES must be a positive integer, got {value:?}")
            })?;
            if !(20..=5000).contains(&samples) {
                return Err("PBS1_MC_SAMPLES must be between 20 and 5000".into());
            }
            config.samples_flop = samples;
            config.samples_turn = samples;
            config.samples_river = samples;
            config.samples_preflop = samples;
        }
        if let Ok(value) = env::var("PBS1_DEBUG") {
            config.debug = parse_bool(&value).map_err(|error| format!("PBS1_DEBUG: {error}"))?;
        }
        if let Ok(value) = env::var("PBS1_BLUEPRINT") {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                config.blueprint_path = Some(trimmed.to_string());
            }
        }
        if let Ok(value) = env::var("PBS1_BLUEPRINT_WEIGHT") {
            let weight = value
                .trim()
                .parse::<f64>()
                .map_err(|_| format!("PBS1_BLUEPRINT_WEIGHT must be a number, got {value:?}"))?;
            if !weight.is_finite() || !(0.0..=1.0).contains(&weight) {
                return Err("PBS1_BLUEPRINT_WEIGHT must be between 0.0 and 1.0".into());
            }
            config.blueprint_weight = weight;
        }
        Ok(config)
    }

    pub fn roll(&self, rng_value: f64) -> f64 {
        if self.deterministic {
            0.5
        } else {
            rng_value
        }
    }

    pub fn samples_for_street(&self, street: poker_core::Street, live_opponents: usize) -> usize {
        let base = match street {
            poker_core::Street::Preflop => self.samples_preflop,
            poker_core::Street::Flop => self.samples_flop,
            poker_core::Street::Turn => self.samples_turn,
            poker_core::Street::River => self.samples_river,
            _ => self.samples_river,
        };
        if live_opponents <= 1 {
            base
        } else {
            (base as f64 / (1.0 + 0.25 * (live_opponents - 1) as f64)).max(80.0) as usize
        }
    }
}
