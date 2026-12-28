//! PBS-1: Protocol v1 poker bot with a mixed preflop blueprint, bounded
//! postflop EV search, opponent range tracking, and cross-hand adaptation.
//!
//! Strategy state stays in-process. Poker rules and the authoritative
//! evaluator remain in `poker-core`; the bot only emits legal Protocol v1
//! decisions and treats `legal_actions` as authoritative.

pub mod actions;
pub mod blueprint;
pub mod bot;
pub mod card;
pub mod config;
pub mod equity;
pub mod hand_info;
pub mod opponent;
pub mod position;
pub mod postflop;
pub mod preflop;
pub mod protocol;
pub mod ranges;
pub mod rng;

pub use bot::PbsBot;
pub use config::Config;
pub use protocol::{DecisionAction, Observation, ParsedRequest};

pub const PROTOCOL_VERSION: u64 = 1;
