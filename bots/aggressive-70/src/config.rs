//! Tunable policy constants for the aggressive 70% VPIP bot.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PremiumTier {
    /// Add pocket tens to the value three-bet tier (`JJ+`, `AK` is the default).
    pub include_tt: bool,
    /// Add ace-queen (suited and offsuit) to the value three-bet tier.
    pub include_aq: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SizingConfig {
    /// Total preflop open size in big blinds.
    pub open_raise_bb: f64,
    /// First isolation multiplier in big blinds; each limper adds one more.
    pub iso_raise_bb_base: f64,
    pub iso_raise_bb_per_limper: f64,
    /// Three-bet multipliers over the current raise, in position and out of position.
    pub three_bet_ip_mult: f64,
    pub three_bet_oop_mult: f64,
    pub value_bet_small: f64,
    pub value_bet_medium: f64,
    pub value_bet_large: f64,
    pub protection_bet: f64,
    pub semi_bluff_bet: f64,
    pub value_raise: f64,
}

impl Default for SizingConfig {
    fn default() -> Self {
        Self {
            open_raise_bb: 2.5,
            iso_raise_bb_base: 3.0,
            iso_raise_bb_per_limper: 1.0,
            three_bet_ip_mult: 3.0,
            three_bet_oop_mult: 4.0,
            value_bet_small: 0.4,
            value_bet_medium: 0.62,
            value_bet_large: 0.78,
            protection_bet: 0.4,
            semi_bluff_bet: 0.5,
            value_raise: 0.75,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PolicyConfig {
    /// Desired long-run voluntary preflop entry frequency.
    /// Position targets are calibrated for a 70% target and scaled linearly.
    pub target_vpip: f64,
    pub premium: PremiumTier,
    /// What fraction of the position target is three-bet isolation vs limping.
    pub iso_raise_target_fraction: f64,
    /// How much wider over-limping may be than the position entry target.
    pub overlimp_target_multiplier: f64,
    /// Fraction of the position entry target used for blind isolation raises.
    pub bb_isolate_fraction: f64,
    pub sizing: SizingConfig,
}

impl Default for PolicyConfig {
    fn default() -> Self {
        Self {
            target_vpip: 0.70,
            premium: PremiumTier::default(),
            iso_raise_target_fraction: 0.79,
            overlimp_target_multiplier: 1.06,
            bb_isolate_fraction: 0.60,
            sizing: SizingConfig::default(),
        }
    }
}

impl PolicyConfig {
    pub fn scale(&self) -> f64 {
        self.target_vpip / 0.70
    }

    /// Default policy with optional operator overrides from environment
    /// variables. Invalid values fail explicitly instead of silently falling
    /// back to a different strategy.
    pub fn from_env() -> Result<Self, String> {
        let mut config = Self::default();
        if let Ok(raw) = std::env::var("AGGRESSIVE_70_TARGET_VPIP") {
            let value: f64 = raw
                .trim()
                .parse()
                .map_err(|_| format!("AGGRESSIVE_70_TARGET_VPIP must be a number, got {raw:?}"))?;
            if !(0.05..=0.95).contains(&value) {
                return Err("AGGRESSIVE_70_TARGET_VPIP must be between 0.05 and 0.95".into());
            }
            config.target_vpip = value;
        }
        config.premium.include_tt = parse_env_flag("AGGRESSIVE_70_PREMIUM_TT")?.unwrap_or(false);
        config.premium.include_aq = parse_env_flag("AGGRESSIVE_70_PREMIUM_AQ")?.unwrap_or(false);
        Ok(config)
    }
}

fn parse_env_flag(name: &str) -> Result<Option<bool>, String> {
    let Ok(raw) = std::env::var(name) else {
        return Ok(None);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(Some(true)),
        "0" | "false" | "no" | "off" => Ok(Some(false)),
        _ => Err(format!("{name} must be one of true/false/1/0, got {raw:?}")),
    }
}
