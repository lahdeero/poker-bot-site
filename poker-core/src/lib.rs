//! Deterministic, transport-agnostic Texas Hold'em rules and hand evaluation.
//!
//! The caller supplies a shuffled deck to [`Game::start_hand`]. No randomness,
//! persistence, serialization, or hidden-card disclosure policy is implicit.

mod betting;
mod cards;
mod chips;
mod config;
mod engine;
mod error;
mod evaluator;
mod events;
mod player;
mod state;

pub use betting::{Action, LegalActions};
pub use cards::{Card, Rank, Suit};
pub use chips::Chips;
pub use config::HoldemRules;
pub use error::{EvalError, GameError};
pub use evaluator::{
    best_holdem_hand, evaluate_five, BestHand, Category, HandRank, PokerVariant, TexasHoldem,
};
pub use events::Event;
pub use player::{HandId, Player, PlayerId};
pub use state::{Game, HandResult, PlayerView, PotAward, PublicView, Street};
