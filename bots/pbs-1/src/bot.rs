//! Stateful PBS-1 orchestrator: opponent model, independent strategy RNG,
//! preflop blueprint, postflop search, and strict action validation.

use poker_core::Street;
use serde_json::Value;

use crate::blueprint::PreflopBlueprint;
use crate::config::Config;
use crate::opponent::OpponentModel;
use crate::postflop::decide_postflop;
use crate::preflop::decide_preflop;
use crate::protocol::{parse_request, DecisionAction, Observation, ParsedRequest};
use crate::rng::{mix_seed, Rng};

#[derive(Clone, Debug)]
pub struct PbsBot {
    config: Config,
    model: OpponentModel,
    blueprint: Option<PreflopBlueprint>,
}

impl PbsBot {
    pub fn new(config: Config) -> Self {
        let blueprint = PreflopBlueprint::load(config.blueprint_path.as_deref());
        if config.debug {
            if let Some(blueprint) = &blueprint {
                eprintln!(
                    "pbs-1: preflop blueprint version={} iterations={} weight={:.2}",
                    blueprint.version, blueprint.iterations, config.blueprint_weight
                );
            } else {
                eprintln!("pbs-1: preflop blueprint unavailable; using chart fallback");
            }
        }
        Self {
            config,
            model: OpponentModel::new(),
            blueprint,
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn model(&self) -> &OpponentModel {
        &self.model
    }

    fn decision_rng(&self, observation: &Observation) -> Rng {
        let game = observation.game_id.as_deref().unwrap_or("");
        let hand = observation.hand_id_string();
        let player = observation.player_id.as_str();
        let street = match observation.street {
            Street::Preflop => "preflop",
            Street::Flop => "flop",
            Street::Turn => "turn",
            Street::River => "river",
            _ => "other",
        };
        let pot = observation.pot.to_string();
        let to_call = observation.legal.to_call.to_string();
        let action_count = observation
            .hand
            .as_ref()
            .map(|hand| hand.actions.len())
            .unwrap_or(0)
            .to_string();
        let seed = mix_seed(
            self.config.seed,
            &[game, &hand, player, street, &pot, &to_call, &action_count],
        );
        Rng::new(seed)
    }

    pub fn decide(&mut self, observation: &Observation) -> Result<DecisionAction, String> {
        self.model.observe(observation);
        let mut rng = self.decision_rng(observation);
        let action = match observation.street {
            Street::Preflop => decide_preflop(
                observation,
                &self.model,
                self.blueprint.as_ref(),
                &self.config,
                &mut rng,
            )?,
            Street::Flop | Street::Turn | Street::River => {
                decide_postflop(observation, &self.model, &self.config, &mut rng)?
            }
            _ => return Err("decision requested on unsupported street".into()),
        };
        observation
            .validate_action(action)
            .map_err(|error| format!("internal illegal action {:?}: {error}", action))?;
        Ok(action)
    }

    pub fn respond(&mut self, request: &Value) -> Result<Value, String> {
        let parsed: ParsedRequest = parse_request(request)?;
        let action = self.decide(&parsed.observation)?;
        Ok(parsed
            .observation
            .decision_response(&parsed.request_id, action))
    }
}
