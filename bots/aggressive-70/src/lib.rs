//! Aggressive 70% VPIP poker bot library.
//!
//! The crate exposes a pure Protocol v1 parser and a stateful policy so the
//! decision rules can be tested without launching a subprocess. The binary
//! target wraps the policy in the JSON Lines protocol loop.

pub mod config;
pub mod hand_score;
pub mod observation;
pub mod policy;
pub mod position;
pub mod postflop;

pub use config::{PolicyConfig, PremiumTier, SizingConfig};
pub use observation::{DecisionAction, Observation, ParsedRequest};
pub use policy::AggressiveBot;

pub const PROTOCOL_VERSION: u64 = 1;
