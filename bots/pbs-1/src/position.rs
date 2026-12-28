//! Position and table-layout inference from public hand context or blind
//! postings. Protocol v1's optional `hand` context supplies the exact button
//! and blinds; legacy requests fall back to public posting inference.

use poker_core::Street;

use crate::protocol::Observation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionRole {
    Early,
    Middle,
    Late,
    SmallBlind,
    BigBlind,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub table_size: usize,
    pub dealt_count: usize,
    pub button_seat: u16,
    pub sb_seat: u16,
    pub bb_seat: u16,
    pub sb_amount: u64,
    pub bb_amount: u64,
    pub dealt_seats: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PositionInfo {
    pub table_size: usize,
    pub dealt_count: usize,
    pub seat: u16,
    pub sb_seat: u16,
    pub bb_seat: u16,
    pub button_seat: u16,
    pub ordinal: Option<usize>,
    pub non_blind_count: usize,
    pub role: PositionRole,
    pub label: String,
    pub in_position: bool,
}

fn next_seat(seats: &[u16], after: u16) -> Option<u16> {
    seats
        .iter()
        .copied()
        .find(|seat| *seat > after)
        .or_else(|| seats.first().copied())
}

fn previous_seat(seats: &[u16], before: u16) -> Option<u16> {
    seats
        .iter()
        .rev()
        .copied()
        .find(|seat| *seat < before)
        .or_else(|| seats.last().copied())
}

pub fn infer_layout(observation: &Observation) -> Layout {
    let mut dealt_seats: Vec<u16>;
    let mut sb_seat = 0u16;
    let mut bb_seat = 0u16;
    let mut button_seat = 0u16;
    let mut sb_amount = 0u64;
    let mut bb_amount = 0u64;
    let mut found = false;

    if let Some(hand) = &observation.hand {
        let seat_by_id: std::collections::HashMap<&str, u16> = observation
            .players
            .iter()
            .map(|player| (player.id.as_str(), player.seat))
            .collect();
        dealt_seats = hand
            .starting_stacks
            .iter()
            .filter(|stack| stack.stack > 0)
            .filter_map(|stack| seat_by_id.get(stack.player_id.as_str()).copied())
            .collect();
        dealt_seats.sort_unstable();
        dealt_seats.dedup();
        if dealt_seats.len() >= 2 {
            let button = seat_by_id
                .get(hand.button_player_id.as_str())
                .copied()
                .or_else(|| {
                    hand.starting_stacks
                        .iter()
                        .find(|stack| stack.player_id == hand.button_player_id)
                        .map(|stack| stack.seat)
                });
            if let Some(button) = button {
                if dealt_seats.contains(&button) {
                    button_seat = button;
                    if dealt_seats.len() == 2 {
                        sb_seat = button;
                        bb_seat = next_seat(&dealt_seats, button).unwrap_or(button);
                    } else {
                        sb_seat = next_seat(&dealt_seats, button).unwrap_or(button);
                        bb_seat = next_seat(&dealt_seats, sb_seat).unwrap_or(sb_seat);
                    }
                    sb_amount = hand.small_blind;
                    bb_amount = hand.big_blind;
                    found = sb_seat != bb_seat;
                }
            }
        }
    } else {
        let mut dealt: Vec<_> = observation
            .players
            .iter()
            .filter(|player| player.stack > 0 || player.total_contribution > 0 || !player.folded)
            .collect();
        dealt.sort_by_key(|player| player.seat);
        dealt_seats = dealt.iter().map(|player| player.seat).collect();
        if dealt.len() >= 2 {
            if let Some(min_positive) = dealt
                .iter()
                .filter(|player| player.street_contribution > 0)
                .map(|player| player.street_contribution)
                .min()
            {
                if let Some(sb) = dealt
                    .iter()
                    .filter(|player| player.street_contribution == min_positive)
                    .min_by_key(|player| player.seat)
                {
                    sb_seat = sb.seat;
                    bb_seat = next_seat(&dealt_seats, sb_seat).unwrap_or(sb_seat);
                    button_seat = if dealt.len() == 2 {
                        sb_seat
                    } else {
                        previous_seat(&dealt_seats, sb_seat).unwrap_or(sb_seat)
                    };
                    sb_amount = sb.street_contribution;
                    bb_amount = dealt
                        .iter()
                        .find(|player| player.seat == bb_seat)
                        .map(|player| player.street_contribution)
                        .unwrap_or(sb_amount.saturating_mul(2));
                    found = sb_seat != bb_seat;
                }
            }
        }
    }

    if !found {
        let mut seats: Vec<u16> = observation
            .players
            .iter()
            .map(|player| player.seat)
            .collect();
        seats.sort_unstable();
        seats.dedup();
        let button = observation.own().seat;
        let sb = if seats.len() == 2 {
            button
        } else {
            next_seat(&seats, button).unwrap_or(button)
        };
        let bb = next_seat(&seats, sb).unwrap_or(sb);
        return Layout {
            table_size: observation.players.len(),
            dealt_count: seats.len().max(2),
            button_seat: button,
            sb_seat: sb,
            bb_seat: bb,
            sb_amount: 1,
            bb_amount: 2,
            dealt_seats: seats,
        };
    }

    Layout {
        table_size: observation.players.len(),
        dealt_count: dealt_seats.len(),
        button_seat,
        sb_seat,
        bb_seat,
        sb_amount,
        bb_amount,
        dealt_seats,
    }
}

pub fn position_label(dealt_seats: &[u16], seat: u16, sb_seat: u16, bb_seat: u16) -> String {
    let dealt_count = dealt_seats.len();
    if dealt_count == 2 {
        return if seat == sb_seat {
            "SB/BTN".into()
        } else {
            "BB".into()
        };
    }
    if seat == sb_seat {
        return "SB".into();
    }
    if seat == bb_seat {
        return "BB".into();
    }
    let m = dealt_count.saturating_sub(2);
    let mut ordinal = 0usize;
    let mut cursor = bb_seat;
    for _ in 0..dealt_count {
        let Some(next) = next_seat(dealt_seats, cursor) else {
            break;
        };
        cursor = next;
        if cursor == sb_seat || cursor == bb_seat {
            continue;
        }
        ordinal += 1;
        if cursor == seat {
            break;
        }
    }
    if ordinal == 0 {
        return "UNKNOWN".into();
    }
    if ordinal == m {
        "BTN".into()
    } else if m >= 2 && ordinal == m - 1 {
        "CO".into()
    } else if ordinal == 1 {
        "UTG".into()
    } else {
        format!("UTG+{}", ordinal - 1)
    }
}

fn role_for(dealt_count: usize, ordinal: Option<usize>, is_sb: bool, is_bb: bool) -> PositionRole {
    if is_sb {
        return PositionRole::SmallBlind;
    }
    if is_bb {
        return PositionRole::BigBlind;
    }
    let m = dealt_count.saturating_sub(2);
    let ordinal = ordinal.unwrap_or(0);
    if ordinal == 0 || m == 0 {
        return PositionRole::Unknown;
    }
    if ordinal >= m.saturating_sub(1) && m >= 1 {
        return PositionRole::Late;
    }
    if ordinal * 3 <= m {
        PositionRole::Early
    } else {
        PositionRole::Middle
    }
}

impl Layout {
    pub fn postflop_in_position(&self, observation: &Observation, seat: u16) -> bool {
        let live_seats: Vec<u16> = observation
            .players
            .iter()
            .filter(|player| !player.folded)
            .map(|player| player.seat)
            .collect();
        compute_in_position(self, &live_seats, seat, Street::Flop)
    }

    pub fn positions(&self, observation: &Observation, seat: u16) -> PositionInfo {
        let ordinal = if self.dealt_count <= 2 || seat == self.sb_seat || seat == self.bb_seat {
            None
        } else {
            let mut index = 0usize;
            let mut cursor = self.bb_seat;
            for _ in 0..self.dealt_count {
                let Some(next) = next_seat(&self.dealt_seats, cursor) else {
                    break;
                };
                cursor = next;
                if cursor == self.sb_seat || cursor == self.bb_seat {
                    continue;
                }
                index += 1;
                if cursor == seat {
                    break;
                }
            }
            (index > 0).then_some(index)
        };
        let non_blind_count = self.dealt_count.saturating_sub(2);
        let role = role_for(
            self.dealt_count,
            ordinal,
            seat == self.sb_seat,
            seat == self.bb_seat,
        );

        let live_seats: Vec<u16> = observation
            .players
            .iter()
            .filter(|player| !player.folded)
            .map(|player| player.seat)
            .collect();
        let in_position = compute_in_position(self, &live_seats, seat, observation.street);

        PositionInfo {
            table_size: self.table_size,
            dealt_count: self.dealt_count,
            seat,
            sb_seat: self.sb_seat,
            bb_seat: self.bb_seat,
            button_seat: self.button_seat,
            ordinal,
            non_blind_count,
            role,
            label: position_label(&self.dealt_seats, seat, self.sb_seat, self.bb_seat),
            in_position,
        }
    }
}

fn compute_in_position(layout: &Layout, live_seats: &[u16], seat: u16, street: Street) -> bool {
    if live_seats.len() < 2 {
        return true;
    }
    let mut seats = live_seats.to_vec();
    seats.sort_unstable();
    seats.dedup();
    if !seats.contains(&seat) {
        return false;
    }
    if seats.len() == 2 {
        // Heads-up: the button acts last postflop and the big blind acts last
        // preflop (button/SB closes preflop action only after the BB acts).
        return match street {
            Street::Preflop => seat == layout.bb_seat,
            _ => seat == layout.button_seat,
        };
    }
    match street {
        Street::Preflop => {
            // Preflop action closes with the big blind, then earlier seats.
            let order = preflop_order(layout, &seats);
            order.last().copied() == Some(seat)
        }
        _ => {
            // Postflop order is the first live seat left of the button through
            // the button. The last actor is the last live seat clockwise
            // before the button.
            let order = postflop_order(layout, &seats);
            order.last().copied() == Some(seat)
        }
    }
}

fn preflop_order(layout: &Layout, live_seats: &[u16]) -> Vec<u16> {
    let mut order = Vec::with_capacity(live_seats.len());
    let mut cursor = layout.bb_seat;
    for _ in 0..live_seats.len() {
        let Some(next) = next_live(live_seats, cursor) else {
            break;
        };
        if order.contains(&next) {
            break;
        }
        order.push(next);
        cursor = next;
    }
    order
}

fn postflop_order(layout: &Layout, live_seats: &[u16]) -> Vec<u16> {
    let mut order = Vec::with_capacity(live_seats.len());
    let mut cursor = layout.button_seat;
    for _ in 0..live_seats.len() {
        let Some(next) = next_live(live_seats, cursor) else {
            break;
        };
        if order.contains(&next) {
            break;
        }
        order.push(next);
        cursor = next;
    }
    order
}

fn next_live(live_seats: &[u16], after: u16) -> Option<u16> {
    live_seats
        .iter()
        .copied()
        .find(|seat| *seat > after)
        .or_else(|| live_seats.first().copied())
}

/// Parse the big blind unit robustly from a hand context or fallback layout.
pub fn big_blind_unit(observation: &Observation) -> u64 {
    if let Some(hand) = &observation.hand {
        if hand.big_blind > 0 {
            return hand.big_blind;
        }
    }
    let layout = infer_layout(observation);
    layout.bb_amount.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hu_button_and_bb_order() {
        let layout = Layout {
            table_size: 2,
            dealt_count: 2,
            button_seat: 1,
            sb_seat: 1,
            bb_seat: 2,
            sb_amount: 50,
            bb_amount: 100,
            dealt_seats: vec![1, 2],
        };
        assert!(compute_in_position(&layout, &[1, 2], 2, Street::Preflop));
        assert!(compute_in_position(&layout, &[1, 2], 1, Street::Flop));
        assert!(!compute_in_position(&layout, &[1, 2], 2, Street::Flop));
    }

    #[test]
    fn sixmax_button_is_last_postflop() {
        let layout = Layout {
            table_size: 6,
            dealt_count: 6,
            button_seat: 6,
            sb_seat: 1,
            bb_seat: 2,
            sb_amount: 50,
            bb_amount: 100,
            dealt_seats: vec![1, 2, 3, 4, 5, 6],
        };
        let seats = [1, 2, 3, 4, 5, 6];
        assert!(compute_in_position(&layout, &seats, 6, Street::Flop));
        assert!(!compute_in_position(&layout, &seats, 3, Street::Flop));
        assert!(compute_in_position(&layout, &seats, 2, Street::Preflop));
    }
}
