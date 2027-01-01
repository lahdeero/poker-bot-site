import assert from "node:assert/strict";
import test from "node:test";
import type { HandDetail, PlayState, PlayLegalActions } from "../src/api.ts";
import { buildHandTimeline, parseChips, tableModelFromTimeline } from "../src/hand/timeline.ts";
import { buildLiveTableModel } from "../src/play/liveFrame.ts";
import { actionPayload, deriveLegalControls, validateActionTotal } from "../src/play/playControls.ts";

const names = { "101": "You", "201": "Bot A", "202": "Bot B" };

function baseState(overrides: Partial<PlayState> = {}): PlayState {
  return {
    game_id: "42",
    match_id: "17",
    status: "running",
    human_player_id: "101",
    hand_number: "1",
    hand_id: "1",
    button_player_id: "101",
    actor_player_id: "101",
    small_blind: "1",
    big_blind: "2",
    street: "preflop",
    board: [],
    pot: "3",
    players: [
      { player_id: "101", name: "You", seat: 0, stack: "199", street_contribution: "1", total_contribution: "1", folded: false, all_in: false, is_human: true },
      { player_id: "201", name: "Bot A", seat: 1, stack: "198", street_contribution: "2", total_contribution: "2", folded: false, all_in: false, is_human: false },
    ],
    starting_stacks: [
      { player_id: "101", seat: 0, stack: "200" },
      { player_id: "201", seat: 1, stack: "200" },
    ],
    actions: [
      { street: "preflop", player_id: "101", kind: "post_small_blind", total: "1" },
      { street: "preflop", player_id: "201", kind: "post_big_blind", total: "2" },
    ],
    hero: { player_id: "101", hole_cards: ["Kh", "Qd"] },
    turn: {
      request_id: "play-42-hand-1-turn-1",
      legal_actions: { to_call: "1", can_fold: true, can_check: false, can_call: true, min_raise_to: "4", max_raise_to: "200" },
    },
    result: null,
    pending_next_hand: false,
    ...overrides,
  };
}

test("buildLiveTableModel maps preflop hole cards, blinds, stacks and pot faithfully", () => {
  const model = buildLiveTableModel(baseState(), names);
  assert.equal(model.players.length, 2);
  assert.equal(model.buttonPlayerId, "101");
  assert.equal(model.smallBlind, 1n);
  assert.equal(model.bigBlind, 2n);
  assert.deepEqual(model.holeCards, { "101": ["Kh", "Qd"] });
  assert.equal(model.frame.kind, "preflop_start");
  assert.equal(model.frame.street, "preflop");
  assert.equal(model.frame.pot, 0n);
  assert.deepEqual(model.frame.contributions, { "101": 1n, "201": 2n });
  assert.deepEqual(model.frame.stacks, { "101": 199n, "201": 198n });
  assert.deepEqual(model.frame.blinds.map(blind => [blind.playerId, blind.amount, blind.big]), [["101", 1n, false], ["201", 2n, true]]);
  assert.equal(model.frame.actorId, "101");
  assert.equal(model.frame.isResult, false);
});

test("buildLiveTableModel maps flop, folded/all-in seats and BigInt chip arithmetic", () => {
  const model = buildLiveTableModel(baseState({
    street: "flop",
    board: ["As", "7h", "2c"],
    pot: "260",
    actor_player_id: "202",
    turn: null,
    actions: [
      ...baseState().actions,
      { street: "preflop", player_id: "101", kind: "raise_to", total: "60" },
      { street: "preflop", player_id: "201", kind: "call", total: "60" },
      { street: "flop", player_id: "101", kind: "all_in", total: "200" },
    ],
    players: [
      { player_id: "101", name: "You", seat: 0, stack: "0", street_contribution: "0", total_contribution: "200", folded: false, all_in: true, is_human: true },
      { player_id: "201", name: "Bot A", seat: 1, stack: "140", street_contribution: "0", total_contribution: "60", folded: false, all_in: false, is_human: false },
      { player_id: "202", name: "Bot B", seat: 2, stack: "200", street_contribution: "0", total_contribution: "0", folded: true, all_in: false, is_human: false },
    ],
  }), names);
  assert.equal(model.frame.street, "flop");
  assert.deepEqual(model.frame.board, ["As", "7h", "2c"]);
  assert.equal(model.frame.pot, 260n);
  assert.deepEqual(model.frame.allIn, ["101"]);
  assert.deepEqual(model.frame.folded, ["202"]);
  assert.equal(model.frame.actorId, "202");
  assert.equal(model.frame.stacks["201"], 140n);
  assert.equal(Object.values(model.frame.stacks).reduce((sum, value) => sum + value, 0n) + model.frame.pot, 600n);
  assert.deepEqual(model.holeCards, { "101": ["Kh", "Qd"] });
});

test("buildLiveTableModel maps result snapshots with revealed cards, awards and winners", () => {
  const model = buildLiveTableModel(baseState({
    street: "result",
    board: ["As", "7h", "2c", "4d", "9s"],
    pot: "120",
    turn: null,
    actor_player_id: null,
    pending_next_hand: true,
    result: {
      hand_number: "1",
      hand_id: "1",
      uuid: "u1",
      awards: [{ amount: "120", winners: ["101"] }],
      winners: ["101"],
      board: ["As", "7h", "2c", "4d", "9s"],
      hole_cards: [
        { player_id: "101", cards: ["Kh", "Qd"] },
        { player_id: "201", cards: ["8c", "8d"] },
      ],
      final_stacks: [
        { player_id: "101", seat: 0, stack: "320" },
        { player_id: "201", seat: 1, stack: "80" },
      ],
    },
  }), names);
  assert.equal(model.frame.kind, "result");
  assert.equal(model.frame.isResult, true);
  assert.equal(model.frame.pot, 120n);
  assert.deepEqual(model.frame.winners, ["101"]);
  assert.deepEqual(model.frame.stacks, { "101": 320n, "201": 80n });
  assert.deepEqual(model.holeCards, { "101": ["Kh", "Qd"], "201": ["8c", "8d"] });
  assert.match(model.frame.description, /You wins 60 BB/);
  assert.equal(model.frame.actorId, null);
});

test("replay and live adapters produce equivalent table render inputs for the same hand start", () => {
  const hand: HandDetail = {
    hand_number: 1,
    hand_id: "1",
    uuid: "u1",
    button_player_id: "101",
    small_blind: "1",
    big_blind: "2",
    starting_stacks: [
      { player_id: "101", seat: 0, stack: "200" },
      { player_id: "201", seat: 1, stack: "200" },
    ],
    board: [],
    events: [
      { type: "hand_started", hand_id: "1", button: "101" },
      { type: "blind_posted", player_id: "101", amount: "1", big: false },
      { type: "blind_posted", player_id: "201", amount: "2", big: true },
    ],
    awards: [],
    final_stacks: [
      { player_id: "101", seat: 0, stack: "199" },
      { player_id: "201", seat: 1, stack: "198" },
    ],
    hole_cards: [{ player_id: "101", cards: ["Kh", "Qd"] }],
  };
  const timeline = buildHandTimeline(hand, names);
  const replay = tableModelFromTimeline(timeline, timeline.frames[0], names);
  const live = buildLiveTableModel(baseState(), names);
  assert.deepEqual(live.players, replay.players);
  assert.equal(live.buttonPlayerId, replay.buttonPlayerId);
  assert.equal(live.smallBlind, replay.smallBlind);
  assert.equal(live.bigBlind, replay.bigBlind);
  assert.deepEqual(live.holeCards, replay.holeCards);
  assert.equal(live.frame.kind, replay.frame.kind);
  assert.equal(live.frame.street, replay.frame.street);
  assert.deepEqual(live.frame.board, replay.frame.board);
  assert.deepEqual(live.frame.stacks, replay.frame.stacks);
  assert.deepEqual(live.frame.contributions, replay.frame.contributions);
  assert.equal(live.frame.pot, replay.frame.pot);
  assert.deepEqual(live.frame.blinds, replay.frame.blinds);
});

test("legal action controls mirror server bounds and validate decimal totals", () => {
  const facingBet: PlayLegalActions = { to_call: "4", can_fold: true, can_check: false, can_call: true, min_raise_to: "8", max_raise_to: "100" };
  const controls = deriveLegalControls(facingBet, { currentBet: "4", heroStack: "96", heroStreetContribution: "0", street: "flop", pot: "40" });
  assert.equal(controls.canFold, true);
  assert.equal(controls.canCheck, false);
  assert.equal(controls.canCall, true);
  assert.equal(controls.canBet, false);
  assert.equal(controls.canRaise, true);
  assert.equal(controls.raiseKind, "raise_to");
  assert.equal(controls.raiseLabel, "Raise to");
  assert.equal(controls.defaultTotal, "8");
  assert.deepEqual(validateActionTotal("4", "raise_to", facingBet, 4n, 2n), { ok: true, total: "8" });
  assert.deepEqual(validateActionTotal("2.5", "raise_to", facingBet, 4n, 2n), { ok: false, error: "Total must be between 4 BB and 50 BB." });
  assert.equal(validateActionTotal("", "raise_to", facingBet, 4n, 2n).ok, false);
  assert.equal(validateActionTotal("abc", "raise_to", facingBet, 4n, 2n).ok, false);
  assert.equal(validateActionTotal("3.5", "raise_to", facingBet, 4n, 2n).ok, false);
  assert.equal(validateActionTotal("4.1", "raise_to", facingBet, 4n, 2n).error, "Enter a total in 0.5 BB steps.");
  assert.equal(validateActionTotal("50.5", "raise_to", facingBet, 4n, 2n).ok, false);
  assert.equal(validateActionTotal("4", "bet", facingBet, 4n, 2n).ok, false);
  assert.equal(validateActionTotal("4", "raise_to", facingBet, 0n, 2n).ok, false);

  const opening: PlayLegalActions = { to_call: "0", can_fold: true, can_check: true, can_call: false, min_raise_to: "2", max_raise_to: "50" };
  const openControls = deriveLegalControls(opening, { currentBet: "0", heroStack: "50", heroStreetContribution: "0" });
  assert.equal(openControls.canCheck, true);
  assert.equal(openControls.canBet, true);
  assert.equal(openControls.canRaise, false);
  assert.equal(openControls.raiseKind, "bet");
  assert.equal(openControls.raiseLabel, "Bet");
  assert.deepEqual(validateActionTotal("1", "bet", opening, 0n, 2n), { ok: true, total: "2" });
  assert.deepEqual(validateActionTotal("12.5", "bet", opening, 0n, 2n), { ok: true, total: "25" });
  assert.equal(validateActionTotal("1", "raise_to", opening, 0n, 2n).ok, false);
  assert.equal(validateActionTotal("25.5", "bet", opening, 0n, 2n).ok, false);
  assert.deepEqual(actionPayload("bet", "12"), { kind: "bet", total: "12" });
  assert.deepEqual(actionPayload("all_in"), { kind: "all_in" });
  assert.deepEqual(actionPayload("check"), { kind: "check" });

  const passive: PlayLegalActions = { to_call: "0", can_fold: true, can_check: true, can_call: false, min_raise_to: null, max_raise_to: null };
  const passiveControls = deriveLegalControls(passive, { currentBet: "0", heroStack: "0", heroStreetContribution: "0" });
  assert.equal(passiveControls.canBet, false);
  assert.equal(passiveControls.canRaise, false);

  const shortCall: PlayLegalActions = { to_call: "10", can_fold: true, can_check: false, can_call: true, min_raise_to: null, max_raise_to: null };
  const shortControls = deriveLegalControls(shortCall, { currentBet: "10", heroStack: "5", heroStreetContribution: "0" });
  assert.equal(shortControls.canCall, true);
  assert.equal(shortControls.canRaise, false);

  assert.equal(openControls.defaultTotal, "2");
  assert.equal(deriveLegalControls(opening, { currentBet: "0", street: "preflop", pot: "3" }).defaultTotal, "2");
  for (const street of ["flop", "turn", "river"]) {
    assert.equal(deriveLegalControls(opening, { currentBet: "0", street, pot: "40" }).defaultTotal, "20");
  }
  assert.equal(deriveLegalControls(opening, { currentBet: "0", street: "flop", pot: "3" }).defaultTotal, "2");
  assert.equal(deriveLegalControls(opening, { currentBet: "0", street: "flop", pot: "400" }).defaultTotal, "50");
  assert.equal(deriveLegalControls(opening, { currentBet: "0", street: "flop", pot: "7" }).defaultTotal, "3");
  assert.equal(deriveLegalControls(facingBet, { currentBet: "4", street: "flop", pot: "40" }).defaultTotal, "8");
});

test("live result mapping keeps chip totals in BigInt and handles split awards", () => {
  const model = buildLiveTableModel(baseState({
    pot: "9",
    board: ["As", "Kd", "Qc", "4h", "8s"],
    result: {
      hand_number: "1",
      hand_id: "1",
      uuid: "u1",
      awards: [{ amount: "9", winners: ["101", "201"] }],
      winners: ["101", "201"],
      board: ["As", "Kd", "Qc", "4h", "8s"],
      hole_cards: [],
      final_stacks: [
        { player_id: "101", seat: 0, stack: "205" },
        { player_id: "201", seat: 1, stack: "195" },
      ],
    },
  }), names);
  assert.equal(model.frame.pot, 9n);
  assert.deepEqual(model.frame.winners, ["101", "201"]);
  assert.match(model.frame.description, /You & Bot A win 4.5 BB/);
  assert.equal(parseChips("205"), 205n);
});
