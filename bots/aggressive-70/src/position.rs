//! Position classification from public preflop blind postings.
//!
//! The protocol observation does not include a literal button field, so the
//! preflop posting pattern is used: the small blind is the smallest positive
//! street contribution and the big blind is the next dealt seat clockwise.

use crate::observation::PlayerObs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionRole {
    Early,
    Middle,
    Late,
    SmallBlind,
    BigBlind,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub table_size: usize,
    pub dealt_count: usize,
    pub sb_seat: u16,
    pub bb_seat: u16,
    pub button_seat: u16,
    pub sb_amount: u64,
    pub bb_amount: u64,
    pub dealt_seats: Vec<u16>,
}

fn dealt_players(players: &[PlayerObs]) -> Vec<&PlayerObs> {
    let mut dealt: Vec<_> = players
        .iter()
        .filter(|p| p.stack > 0 || p.total_contribution > 0 || !p.folded)
        .collect();
    dealt.sort_by_key(|p| p.seat);
    dealt
}

fn next_seat(seats: &[u16], after: u16) -> Option<u16> {
    if seats.is_empty() {
        return None;
    }
    seats
        .iter()
        .copied()
        .find(|seat| *seat > after)
        .or_else(|| seats.first().copied())
}

fn previous_seat(seats: &[u16], before: u16) -> Option<u16> {
    if seats.is_empty() {
        return None;
    }
    seats
        .iter()
        .rev()
        .copied()
        .find(|seat| *seat < before)
        .or_else(|| seats.last().copied())
}

/// Infer blind seats and amounts from a preflop observation.
pub fn infer_preflop_layout(players: &[PlayerObs]) -> Option<Layout> {
    let dealt = dealt_players(players);
    if dealt.len() < 2 {
        return None;
    }
    let dealt_seats: Vec<u16> = dealt.iter().map(|p| p.seat).collect();
    let min_positive = dealt
        .iter()
        .filter(|p| p.street_contribution > 0)
        .map(|p| p.street_contribution)
        .min()?;
    let sb = dealt
        .iter()
        .filter(|p| p.street_contribution == min_positive)
        .min_by_key(|p| p.seat)?;
    let sb_seat = sb.seat;
    let bb_seat = next_seat(&dealt_seats, sb_seat)?;
    if bb_seat == sb_seat {
        return None;
    }
    let bb = dealt.iter().find(|p| p.seat == bb_seat)?;
    let dealt_count = dealt.len();
    let button_seat = if dealt_count == 2 {
        sb_seat
    } else {
        previous_seat(&dealt_seats, sb_seat)?
    };
    if bb.street_contribution < sb.street_contribution {
        return None;
    }
    Some(Layout {
        table_size: players.len(),
        dealt_count,
        sb_seat,
        bb_seat,
        button_seat,
        sb_amount: sb.street_contribution,
        bb_amount: bb.street_contribution,
        dealt_seats,
    })
}

/// Shared label logic used by both the bot and the evaluation harness.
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
        return PositionRole::Middle;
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
    pub fn positions(&self, seat: u16) -> PositionInfo {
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
            in_position: role == PositionRole::Late,
        }
    }
}

pub fn fallback_position(players: &[PlayerObs], seat: u16) -> PositionInfo {
    let dealt = dealt_players(players);
    let dealt_count = dealt.len();
    let non_blind_count = dealt_count.saturating_sub(2);
    PositionInfo {
        table_size: players.len(),
        dealt_count,
        seat,
        sb_seat: 0,
        bb_seat: 0,
        button_seat: 0,
        ordinal: None,
        non_blind_count,
        role: PositionRole::Middle,
        label: "UNKNOWN".into(),
        in_position: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(seat: u16, street: u64, folded: bool) -> PlayerObs {
        PlayerObs {
            id: seat.to_string(),
            seat,
            stack: 500,
            street_contribution: street,
            total_contribution: street,
            folded,
            all_in: false,
            hole_cards: None,
        }
    }

    #[test]
    fn six_max_blinds_and_positions_are_derived() {
        let mut players = vec![
            player(1, 0, false),
            player(2, 0, false),
            player(3, 0, false),
            player(4, 1, false),
            player(5, 2, false),
            player(6, 0, false),
        ];
        // Rotate so the button is seat 1: SB seat 2, BB seat 3.
        players[1].street_contribution = 1;
        players[2].street_contribution = 2;
        players[3].street_contribution = 0;
        players[4].street_contribution = 0;
        let layout = infer_preflop_layout(&players).unwrap();
        assert_eq!(layout.sb_seat, 2);
        assert_eq!(layout.bb_seat, 3);
        assert_eq!(layout.button_seat, 1);
        assert_eq!(layout.positions(4).label, "UTG");
        assert_eq!(layout.positions(4).role, PositionRole::Early);
        assert_eq!(layout.positions(5).label, "UTG+1");
        assert_eq!(layout.positions(5).role, PositionRole::Middle);
        assert_eq!(layout.positions(6).label, "CO");
        assert_eq!(layout.positions(6).role, PositionRole::Late);
        assert_eq!(layout.positions(1).label, "BTN");
        assert_eq!(layout.positions(1).role, PositionRole::Late);
        assert_eq!(layout.positions(2).label, "SB");
        assert_eq!(layout.positions(2).role, PositionRole::SmallBlind);
        assert_eq!(layout.positions(3).label, "BB");
        assert_eq!(layout.positions(3).role, PositionRole::BigBlind);
    }

    #[test]
    fn heads_up_button_is_small_blind() {
        let players = vec![player(1, 1, false), player(2, 2, false)];
        let layout = infer_preflop_layout(&players).unwrap();
        assert_eq!(layout.sb_seat, 1);
        assert_eq!(layout.bb_seat, 2);
        assert_eq!(layout.button_seat, 1);
        assert_eq!(layout.positions(1).role, PositionRole::SmallBlind);
        assert_eq!(layout.positions(2).role, PositionRole::BigBlind);
    }

    #[test]
    fn raiser_contribution_does_not_hide_blinds() {
        let players = vec![
            player(1, 0, false),
            player(2, 1, false),
            player(3, 2, false),
            player(4, 8, false),
            player(5, 0, true),
            player(6, 0, false),
        ];
        let layout = infer_preflop_layout(&players).unwrap();
        assert_eq!(layout.sb_seat, 2);
        assert_eq!(layout.bb_seat, 3);
        assert_eq!(layout.bb_amount, 2);
        // Seat 4 is still UTG; seat 5 folded with stack still present and is dealt.
        assert_eq!(layout.positions(4).label, "UTG");
        assert_eq!(layout.positions(6).label, "CO");
    }
}
