//! Cross-hand opponent modeling and per-hand public action history.
//!
//! The model consumes only public actions and awards from `hand` /
//! `previous_hands` and never reads opponent hole cards. Statistics are
//! updated incrementally per hand (with diff accounting) so repeated
//! `previous_hands` snapshots do not double count.

use poker_core::Street;
use std::collections::HashMap;

use crate::position::infer_layout;
use crate::protocol::{Award, Observation, PublicAction, PublicActionKind, PublicStack};

#[derive(Clone, Debug, Default)]
pub struct OpponentHistory {
    pub acted_preflop: bool,
    pub preflop_raises: u32,
    pub preflop_calls: u32,
    pub preflop_limped: bool,
    pub preflop_checked: bool,
    pub preflop_folded: bool,
    pub preflop_all_in: bool,
    pub postflop_aggressive: u32,
    pub postflop_calls: u32,
    pub postflop_checks: u32,
    pub folded_postflop: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub hands: u64,
    pub vpip_hands: u64,
    pub pfr_hands: u64,
    pub threebet_opps: u64,
    pub threebets: u64,
    pub fourbet_opps: u64,
    pub fourbets: u64,
    pub preflop_raises: u64,
    pub preflop_calls: u64,
    pub preflop_folds: u64,
    pub preflop_checks: u64,
    pub faced_bet: u64,
    pub folded_to_bet: u64,
    pub called_bet: u64,
    pub postflop_aggressive: u64,
    pub postflop_calls: u64,
    pub postflop_checks: u64,
    pub postflop_folds: u64,
    pub cbet_opps: u64,
    pub cbets: u64,
    pub saw_flop: u64,
    pub showdowns: u64,
    pub showdown_wins: u64,
}

fn shrunk(numerator: u64, denominator: u64, prior: f64, prior_weight: f64) -> f64 {
    let n = denominator as f64;
    if n <= 0.0 {
        return prior;
    }
    (numerator as f64 + prior * prior_weight) / (n + prior_weight)
}

impl Profile {
    fn add_assign(&mut self, other: &Profile) {
        self.hands += other.hands;
        self.vpip_hands += other.vpip_hands;
        self.pfr_hands += other.pfr_hands;
        self.threebet_opps += other.threebet_opps;
        self.threebets += other.threebets;
        self.fourbet_opps += other.fourbet_opps;
        self.fourbets += other.fourbets;
        self.preflop_raises += other.preflop_raises;
        self.preflop_calls += other.preflop_calls;
        self.preflop_folds += other.preflop_folds;
        self.preflop_checks += other.preflop_checks;
        self.faced_bet += other.faced_bet;
        self.folded_to_bet += other.folded_to_bet;
        self.called_bet += other.called_bet;
        self.postflop_aggressive += other.postflop_aggressive;
        self.postflop_calls += other.postflop_calls;
        self.postflop_checks += other.postflop_checks;
        self.postflop_folds += other.postflop_folds;
        self.cbet_opps += other.cbet_opps;
        self.cbets += other.cbets;
        self.saw_flop += other.saw_flop;
        self.showdowns += other.showdowns;
        self.showdown_wins += other.showdown_wins;
    }

    fn sub_assign(&mut self, other: &Profile) {
        self.hands = self.hands.saturating_sub(other.hands);
        self.vpip_hands = self.vpip_hands.saturating_sub(other.vpip_hands);
        self.pfr_hands = self.pfr_hands.saturating_sub(other.pfr_hands);
        self.threebet_opps = self.threebet_opps.saturating_sub(other.threebet_opps);
        self.threebets = self.threebets.saturating_sub(other.threebets);
        self.fourbet_opps = self.fourbet_opps.saturating_sub(other.fourbet_opps);
        self.fourbets = self.fourbets.saturating_sub(other.fourbets);
        self.preflop_raises = self.preflop_raises.saturating_sub(other.preflop_raises);
        self.preflop_calls = self.preflop_calls.saturating_sub(other.preflop_calls);
        self.preflop_folds = self.preflop_folds.saturating_sub(other.preflop_folds);
        self.preflop_checks = self.preflop_checks.saturating_sub(other.preflop_checks);
        self.faced_bet = self.faced_bet.saturating_sub(other.faced_bet);
        self.folded_to_bet = self.folded_to_bet.saturating_sub(other.folded_to_bet);
        self.called_bet = self.called_bet.saturating_sub(other.called_bet);
        self.postflop_aggressive = self
            .postflop_aggressive
            .saturating_sub(other.postflop_aggressive);
        self.postflop_calls = self.postflop_calls.saturating_sub(other.postflop_calls);
        self.postflop_checks = self.postflop_checks.saturating_sub(other.postflop_checks);
        self.postflop_folds = self.postflop_folds.saturating_sub(other.postflop_folds);
        self.cbet_opps = self.cbet_opps.saturating_sub(other.cbet_opps);
        self.cbets = self.cbets.saturating_sub(other.cbets);
        self.saw_flop = self.saw_flop.saturating_sub(other.saw_flop);
        self.showdowns = self.showdowns.saturating_sub(other.showdowns);
        self.showdown_wins = self.showdown_wins.saturating_sub(other.showdown_wins);
    }

    pub fn vpip(&self) -> f64 {
        shrunk(self.vpip_hands, self.hands, 0.40, 12.0)
    }

    pub fn pfr(&self) -> f64 {
        shrunk(self.pfr_hands, self.hands, 0.22, 12.0)
    }

    pub fn threebet_frequency(&self) -> f64 {
        shrunk(self.threebets, self.threebet_opps, 0.10, 6.0)
    }

    pub fn fold_to_bet(&self) -> f64 {
        shrunk(self.folded_to_bet, self.faced_bet, 0.42, 8.0)
    }

    pub fn call_frequency(&self) -> f64 {
        shrunk(self.called_bet, self.faced_bet, 0.40, 8.0)
    }

    pub fn aggression(&self) -> f64 {
        let aggressive = self.postflop_aggressive as f64 + 0.3 * self.preflop_raises as f64;
        let passive = self.postflop_calls as f64 + 0.5 * self.preflop_calls as f64;
        (aggressive + 1.2) / (passive + 1.2)
    }

    pub fn aggression_score(&self) -> f64 {
        ((self.aggression() - 1.0) / 2.0).clamp(0.0, 1.0)
    }

    pub fn station_score(&self) -> f64 {
        let call_adv = (self.call_frequency() - self.fold_to_bet()).max(0.0);
        let vpip_pfr_gap = (self.vpip() - self.pfr()).clamp(0.0, 0.7) / 0.7;
        (0.6 * call_adv / 0.5 + 0.4 * vpip_pfr_gap).clamp(0.0, 1.0)
    }

    pub fn overfold_score(&self) -> f64 {
        ((self.fold_to_bet() - 0.42) / 0.35).clamp(0.0, 1.0)
    }

    pub fn bluff_floor(&self) -> f64 {
        (0.26 + 0.22 * (self.aggression_score() - 0.25) - 0.22 * self.station_score())
            .clamp(0.10, 0.55)
    }

    pub fn cbet_frequency(&self) -> f64 {
        shrunk(self.cbets, self.cbet_opps, 0.55, 6.0)
    }

    pub fn wtsd(&self) -> f64 {
        shrunk(self.showdowns, self.saw_flop, 0.30, 8.0)
    }

    pub fn facing_bet_call_adjust(&self) -> f64 {
        // Positive -> call wider (bluffy/aggressive opponent or station that
        // under-bluffs is handled by fold density), negative -> respect a
        // tight aggressor's bets.
        let bluffy = (self.aggression_score() - 0.30) * 0.10;
        let tight = (self.vpip() - 0.40).clamp(-0.25, 0.25) * 0.08;
        (bluffy + tight).clamp(-0.035, 0.035)
    }

    pub fn value_thinness(&self) -> f64 {
        // Positive when thin value is attractive (calling stations / loose
        // callers), negative against tight or over-folding opponents.
        let station = self.station_score();
        let foldiness = self.overfold_score();
        (0.6 * station - 0.3 * foldiness).clamp(-0.3, 0.6)
    }

    pub fn bluff_attractiveness(&self) -> f64 {
        // Bounded exploit modifier for pure bluff frequency.
        (0.35 * self.overfold_score() + 0.20 * self.aggression_score()
            - 0.70 * self.station_score())
        .clamp(-0.60, 0.60)
    }
}

/// Aggregate counts from a single public hand for one player.
pub fn contribution_from_actions(
    player_id: &str,
    actions: &[PublicAction],
    starting_stacks: &[PublicStack],
    board_len: usize,
    awards: &[Award],
) -> Profile {
    let mut profile = Profile::default();
    let participates = starting_stacks
        .iter()
        .any(|stack| stack.player_id == player_id)
        || actions.iter().any(|action| action.player_id == player_id);
    if !participates {
        return profile;
    }
    profile.hands = 1;

    let mut street_contrib: HashMap<String, u64> = HashMap::new();
    let mut current_street: Option<Street> = None;
    let mut street_max = 0u64;
    let mut preflop_raises = 0u32;
    let mut preflop_aggressor: Option<String> = None;
    let mut target_folded = false;
    let mut target_vpip = false;
    let mut target_pfr = false;
    let mut target_saw_flop = false;
    let mut target_faced_threebet_opp = false;
    let mut target_faced_fourbet_opp = false;
    let mut target_threebet = false;
    let mut target_fourbet = false;

    for action in actions {
        if current_street != Some(action.street) {
            current_street = Some(action.street);
            street_contrib.clear();
            street_max = 0;
        }
        let prev_total = street_contrib.get(&action.player_id).copied().unwrap_or(0);
        let to_call = street_max.saturating_sub(prev_total);
        let is_raise = action.kind.is_aggressive() && action.total > street_max;

        if action.player_id == player_id {
            match action.street {
                Street::Preflop => match action.kind {
                    PublicActionKind::PostSmallBlind | PublicActionKind::PostBigBlind => {}
                    PublicActionKind::Fold => {
                        profile.preflop_folds += 1;
                        target_folded = true;
                        if to_call > 0 {
                            profile.faced_bet += 1;
                            profile.folded_to_bet += 1;
                        }
                        if preflop_raises == 1 {
                            target_faced_threebet_opp = true;
                        } else if preflop_raises >= 2 {
                            target_faced_fourbet_opp = true;
                        }
                    }
                    PublicActionKind::Check => {
                        profile.preflop_checks += 1;
                        if preflop_raises == 1 {
                            target_faced_threebet_opp = true;
                        } else if preflop_raises >= 2 {
                            target_faced_fourbet_opp = true;
                        }
                    }
                    PublicActionKind::Call => {
                        profile.preflop_calls += 1;
                        if to_call > 0 {
                            profile.faced_bet += 1;
                            profile.called_bet += 1;
                        }
                        if !target_vpip {
                            target_vpip = true;
                            profile.vpip_hands += 1;
                        }
                        if preflop_raises == 1 {
                            target_faced_threebet_opp = true;
                        } else if preflop_raises >= 2 {
                            target_faced_fourbet_opp = true;
                        }
                    }
                    PublicActionKind::Bet | PublicActionKind::RaiseTo | PublicActionKind::AllIn => {
                        if is_raise {
                            if !target_vpip {
                                target_vpip = true;
                                profile.vpip_hands += 1;
                            }
                            if !target_pfr {
                                target_pfr = true;
                                profile.pfr_hands += 1;
                            }
                            profile.preflop_raises += 1;
                            if preflop_raises == 1 {
                                target_faced_threebet_opp = true;
                                target_threebet = true;
                            } else if preflop_raises >= 2 {
                                target_faced_fourbet_opp = true;
                                target_fourbet = true;
                            }
                        } else {
                            // All-in call counted as a call.
                            profile.preflop_calls += 1;
                            if to_call > 0 {
                                profile.faced_bet += 1;
                                profile.called_bet += 1;
                            }
                            if !target_vpip {
                                target_vpip = true;
                                profile.vpip_hands += 1;
                            }
                            if preflop_raises == 1 {
                                target_faced_threebet_opp = true;
                            } else if preflop_raises >= 2 {
                                target_faced_fourbet_opp = true;
                            }
                        }
                    }
                },
                _ => {
                    if !target_saw_flop {
                        target_saw_flop = true;
                        profile.saw_flop += 1;
                    }
                    match action.kind {
                        PublicActionKind::Fold => {
                            profile.postflop_folds += 1;
                            target_folded = true;
                            if to_call > 0 {
                                profile.faced_bet += 1;
                                profile.folded_to_bet += 1;
                            }
                        }
                        PublicActionKind::Check => {
                            profile.postflop_checks += 1;
                            if action.street == Street::Flop
                                && street_max == 0
                                && preflop_aggressor.as_deref() == Some(player_id)
                            {
                                profile.cbet_opps += 1;
                            }
                        }
                        PublicActionKind::Call => {
                            profile.postflop_calls += 1;
                            if to_call > 0 {
                                profile.faced_bet += 1;
                                profile.called_bet += 1;
                            }
                        }
                        PublicActionKind::Bet
                        | PublicActionKind::RaiseTo
                        | PublicActionKind::AllIn => {
                            let cbet_opportunity = action.street == Street::Flop
                                && street_max == 0
                                && preflop_aggressor.as_deref() == Some(player_id);
                            if is_raise || to_call == 0 {
                                profile.postflop_aggressive += 1;
                            } else {
                                profile.postflop_calls += 1;
                                if to_call > 0 {
                                    profile.faced_bet += 1;
                                    profile.called_bet += 1;
                                }
                            }
                            if cbet_opportunity {
                                profile.cbet_opps += 1;
                                profile.cbets += 1;
                            }
                        }
                        PublicActionKind::PostSmallBlind | PublicActionKind::PostBigBlind => {}
                    }
                }
            }
        }

        // Track global preflop raise count only for live meaningful actions.
        if action.street == Street::Preflop && is_raise && !action.kind.is_blind() {
            preflop_raises += 1;
            preflop_aggressor = Some(action.player_id.clone());
        }

        street_contrib.insert(action.player_id.clone(), action.total);
        street_max = street_max.max(action.total);
    }

    if target_faced_threebet_opp {
        profile.threebet_opps += 1;
    }
    if target_threebet {
        profile.threebets += 1;
    }
    if target_faced_fourbet_opp {
        profile.fourbet_opps += 1;
    }
    if target_fourbet {
        profile.fourbets += 1;
    }
    if board_len >= 3 && !target_folded && !target_saw_flop {
        profile.saw_flop += 1;
    }
    if board_len == 5 && !target_folded {
        let folded_count = actions
            .iter()
            .filter(|action| action.kind == PublicActionKind::Fold)
            .map(|action| action.player_id.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len();
        let player_count = starting_stacks.len();
        if player_count.saturating_sub(folded_count) >= 2 {
            profile.showdowns += 1;
            if awards
                .iter()
                .any(|award| award.winners.iter().any(|winner| winner == player_id))
            {
                profile.showdown_wins += 1;
            }
        }
    }
    // Avoid warnings for fields tracked but only used for future extensions.
    let _ = preflop_aggressor.is_some();
    profile
}

pub fn history_from_actions(player_id: &str, actions: &[PublicAction]) -> OpponentHistory {
    let mut history = OpponentHistory::default();
    let mut street_contrib: HashMap<String, u64> = HashMap::new();
    let mut current_street: Option<Street> = None;
    let mut street_max = 0u64;
    let mut preflop_raises = 0u32;

    for action in actions {
        if current_street != Some(action.street) {
            current_street = Some(action.street);
            street_contrib.clear();
            street_max = 0;
        }
        let prev_total = street_contrib.get(&action.player_id).copied().unwrap_or(0);
        let is_raise = action.kind.is_aggressive() && action.total > street_max;
        if action.player_id == player_id {
            match action.street {
                Street::Preflop => match action.kind {
                    PublicActionKind::PostSmallBlind | PublicActionKind::PostBigBlind => {}
                    PublicActionKind::Fold => {
                        history.acted_preflop = true;
                        history.preflop_folded = true;
                    }
                    PublicActionKind::Check => {
                        history.acted_preflop = true;
                        history.preflop_checked = true;
                    }
                    PublicActionKind::Call => {
                        history.acted_preflop = true;
                        if preflop_raises == 0 {
                            history.preflop_limped = true;
                        } else {
                            history.preflop_calls += 1;
                        }
                    }
                    PublicActionKind::Bet | PublicActionKind::RaiseTo | PublicActionKind::AllIn => {
                        history.acted_preflop = true;
                        if is_raise {
                            history.preflop_raises += 1;
                        } else {
                            history.preflop_calls += 1;
                        }
                        if action.kind == PublicActionKind::AllIn {
                            history.preflop_all_in = true;
                        }
                    }
                },
                _ => match action.kind {
                    PublicActionKind::Fold => history.folded_postflop = true,
                    PublicActionKind::Check => history.postflop_checks += 1,
                    PublicActionKind::Call => history.postflop_calls += 1,
                    PublicActionKind::Bet | PublicActionKind::RaiseTo | PublicActionKind::AllIn => {
                        if is_raise || prev_total == 0 {
                            history.postflop_aggressive += 1;
                        } else {
                            history.postflop_calls += 1;
                        }
                    }
                    PublicActionKind::PostSmallBlind | PublicActionKind::PostBigBlind => {}
                },
            }
        }
        if action.street == Street::Preflop && is_raise && !action.kind.is_blind() {
            preflop_raises += 1;
        }
        street_contrib.insert(action.player_id.clone(), action.total);
        street_max = street_max.max(action.total);
    }
    history
}

pub fn history_from_observation(
    observation: &Observation,
    player: &crate::protocol::PlayerObs,
) -> OpponentHistory {
    let mut history = OpponentHistory::default();
    if player.folded {
        if observation.street == Street::Preflop {
            history.acted_preflop = true;
            history.preflop_folded = true;
        } else {
            history.folded_postflop = true;
        }
        return history;
    }
    let layout = infer_layout(observation);
    let bb = layout.bb_amount.max(1);
    let current_bet = observation.current_bet();
    match observation.street {
        Street::Preflop => {
            if player.street_contribution > bb {
                history.acted_preflop = true;
                history.preflop_raises = 1;
            } else if player.street_contribution == bb && current_bet > bb {
                history.acted_preflop = true;
                history.preflop_calls = 1;
            } else if player.street_contribution > 0 && player.street_contribution < bb {
                history.acted_preflop = true;
                history.preflop_limped = true;
            } else if current_bet > bb {
                history.acted_preflop = true;
                history.preflop_calls = 1;
            }
        }
        _ => {
            if player.street_contribution == current_bet && current_bet > 0 {
                history.postflop_aggressive = 1;
            } else if player.street_contribution > 0 {
                history.postflop_calls = 1;
            } else {
                history.postflop_checks = 1;
            }
        }
    }
    history
}

/// Stateful cross-hand opponent model.
#[derive(Clone, Debug, Default)]
pub struct OpponentModel {
    aggregates: HashMap<String, Profile>,
    per_hand: HashMap<String, HashMap<String, Profile>>,
}

impl OpponentModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn observe(&mut self, observation: &Observation) {
        let own_id = observation.player_id.as_str();

        for previous in &observation.previous_hands {
            for stack in &previous.starting_stacks {
                if stack.stack == 0 || stack.player_id == own_id {
                    continue;
                }
                let contribution = contribution_from_actions(
                    &stack.player_id,
                    &previous.actions,
                    &previous.starting_stacks,
                    previous.board.len(),
                    &previous.awards,
                );
                self.update_hand(&stack.player_id, &previous.hand_id, contribution);
            }
        }

        if let Some(hand) = &observation.hand {
            for stack in &hand.starting_stacks {
                if stack.stack == 0 || stack.player_id == own_id {
                    continue;
                }
                let contribution = contribution_from_actions(
                    &stack.player_id,
                    &hand.actions,
                    &hand.starting_stacks,
                    observation.board.len(),
                    &[],
                );
                self.update_hand(&stack.player_id, &hand.hand_id, contribution);
            }
        }
    }

    fn update_hand(&mut self, player_id: &str, hand_id: &str, contribution: Profile) {
        let old = self
            .per_hand
            .entry(player_id.to_string())
            .or_default()
            .insert(hand_id.to_string(), contribution.clone())
            .unwrap_or_default();
        let aggregate = self.aggregates.entry(player_id.to_string()).or_default();
        aggregate.sub_assign(&old);
        aggregate.add_assign(&contribution);
    }

    pub fn profile(&self, player_id: &str) -> Profile {
        self.aggregates.get(player_id).cloned().unwrap_or_default()
    }

    pub fn history(&self, observation: &Observation, player_id: &str) -> OpponentHistory {
        if let Some(hand) = &observation.hand {
            return history_from_actions(player_id, &hand.actions);
        }
        if let Some(player) = observation
            .players
            .iter()
            .find(|player| player.id == player_id)
        {
            return history_from_observation(observation, player);
        }
        OpponentHistory::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{parse_request, ParsedRequest};
    use serde_json::json;

    #[test]
    fn vpip_and_fold_to_bet_are_tracked() {
        let request = json!({
            "protocol_version":1,"type":"decision_request","request_id":"r1",
            "game_id":"1","hand_id":"10","player_id":"1",
            "hand":{
                "hand_number":"10","hand_id":"10","button_player_id":"1",
                "small_blind":"50","big_blind":"100",
                "starting_stacks":[
                    {"player_id":"1","seat":1,"stack":"1000"},
                    {"player_id":"2","seat":2,"stack":"1000"}
                ],
                "actions":[
                    {"street":"preflop","player_id":"2","kind":"post_small_blind","total":"50"},
                    {"street":"preflop","player_id":"1","kind":"post_big_blind","total":"100"},
                    {"street":"preflop","player_id":"2","kind":"raise_to","total":"300"},
                    {"street":"preflop","player_id":"1","kind":"call","total":"300"},
                    {"street":"flop","player_id":"1","kind":"bet","total":"400"},
                    {"street":"flop","player_id":"2","kind":"fold","total":"300"}
                ]
            },
            "observation":{
                "street":"preflop","board":[],"pot":"600","actor":"1",
                "players":[
                    {"id":"1","seat":1,"stack":"700","street_contribution":"300","total_contribution":"300","folded":false,"all_in":false,"hole_cards":["As","Kd"]},
                    {"id":"2","seat":2,"stack":"700","street_contribution":"300","total_contribution":"300","folded":false,"all_in":false,"hole_cards":null}
                ],
                "legal_actions":{"to_call":"0","can_fold":true,"can_check":true,"can_call":false,"min_raise_to":"500","max_raise_to":"1000"}
            }
        });
        let parsed: ParsedRequest = parse_request(&request).unwrap();
        let mut model = OpponentModel::new();
        model.observe(&parsed.observation);
        let profile = model.profile("2");
        assert_eq!(profile.hands, 1);
        assert_eq!(profile.vpip_hands, 1);
        assert_eq!(profile.pfr_hands, 1);
        assert_eq!(profile.faced_bet, 1);
        assert_eq!(profile.folded_to_bet, 1);
        assert_eq!(profile.postflop_folds, 1);
        let history = model.history(&parsed.observation, "2");
        assert_eq!(history.preflop_raises, 1);
        assert!(history.folded_postflop);
    }

    #[test]
    fn repeated_previous_hand_snapshots_do_not_double_count() {
        let mut parsed = None;
        for _ in 0..2 {
            let request = json!({
                "protocol_version":1,"type":"decision_request","request_id":"r1",
                "game_id":"1","hand_id":"11","player_id":"1",
                "previous_hands":[{
                    "hand_number":"10","hand_id":"10","button_player_id":"1",
                    "small_blind":"50","big_blind":"100",
                    "starting_stacks":[
                        {"player_id":"1","seat":1,"stack":"1000"},
                        {"player_id":"2","seat":2,"stack":"1000"}
                    ],
                    "board":["2c","3d","4h","5s","9c"],
                    "actions":[
                        {"street":"preflop","player_id":"2","kind":"post_small_blind","total":"50"},
                        {"street":"preflop","player_id":"1","kind":"post_big_blind","total":"100"},
                        {"street":"preflop","player_id":"2","kind":"raise_to","total":"300"},
                        {"street":"preflop","player_id":"1","kind":"call","total":"300"}
                    ],
                    "awards":[{"amount":"600","winners":["1"]}],
                    "final_stacks":[
                        {"player_id":"1","seat":1,"stack":"1300"},
                        {"player_id":"2","seat":2,"stack":"700"}
                    ]
                }],
                "observation":{
                    "street":"preflop","board":[],"pot":"150","actor":"1",
                    "players":[
                        {"id":"1","seat":1,"stack":"1000","street_contribution":"100","total_contribution":"100","folded":false,"all_in":false,"hole_cards":["As","Kd"]},
                        {"id":"2","seat":2,"stack":"1000","street_contribution":"50","total_contribution":"50","folded":false,"all_in":false,"hole_cards":null}
                    ],
                    "legal_actions":{"to_call":"50","can_fold":true,"can_check":false,"can_call":true,"min_raise_to":"200","max_raise_to":"1000"}
                }
            });
            parsed = Some(parse_request(&request).unwrap());
        }
        let parsed = parsed.unwrap();
        let mut model = OpponentModel::new();
        model.observe(&parsed.observation);
        model.observe(&parsed.observation);
        assert_eq!(model.profile("2").hands, 1);
    }
}
