import assert from "node:assert/strict";
import test from "node:test";
import type { HandAward, HandDetail, HandEvent, HandStack } from "../src/api.ts";
import {
  actionLabel,
  awardShares,
  buildHandTimeline,
  clampFrameIndex,
  findStreetBoundary,
  formatBigBlinds,
  formatBigBlindValue,
  nextFrameIndex,
  nextStreetFrameIndex,
  parseBigBlindsToChips,
  parseChips,
  previousFrameIndex,
  previousStreetFrameIndex,
  sortHandSummaries,
} from "../src/hand/timeline.ts";

const names = {
  "101": "Calling Station A",
  "102": "Calling Station B",
  "201": "Aggressive 70 A",
};

function stacks(entries: [string, number, string][]): HandStack[] {
  return entries.map(([player_id, seat, stack]) => ({ player_id, seat, stack }));
}

function hand(events: HandEvent[], awards: HandAward[], starting: HandStack[], finalStacks: HandStack[], button = "101"): HandDetail {
  return {
    hand_number: 1,
    hand_id: "1",
    uuid: "00000000-0000-4000-8000-000000000001",
    button_player_id: button,
    small_blind: "1",
    big_blind: "2",
    starting_stacks: starting,
    board: [],
    events,
    awards,
    final_stacks: finalStacks,
  };
}

function chipSum(values: Record<string, bigint>): bigint {
  return Object.values(values).reduce((sum, value) => sum + value, 0n);
}

test("preflop fold has only preflop and result street boundaries and clamps navigation", () => {
  const starting = stacks([["101", 0, "100"], ["102", 1, "100"]]);
  const finalStacks = stacks([["101", 0, "99"], ["102", 1, "101"]]);
  const events: HandEvent[] = [
    { type: "hand_started", hand_id: "1", button: "101" },
    { type: "blind_posted", player_id: "101", amount: "1", big: false },
    { type: "blind_posted", player_id: "102", amount: "2", big: true },
    { type: "cards_dealt", player_id: "101" },
    { type: "cards_dealt", player_id: "102" },
    { type: "action", player_id: "101", action: "fold", paid: "0", total: null },
    { type: "player_folded", player_id: "101" },
    { type: "pot_awarded", amount: "3", winners: ["102"] },
    { type: "hand_completed", hand_id: "1" },
  ];
  const timeline = buildHandTimeline(hand(events, [{ amount: "3", winners: ["102"] }], starting, finalStacks), names);
  assert.equal(timeline.frames.length, 3);
  assert.equal(timeline.frames[0].kind, "preflop_start");
  assert.equal(timeline.frames[0].pot, 0n);
  assert.deepEqual(timeline.frames[0].contributions, { "101": 1n, "102": 2n });
  assert.deepEqual(timeline.frames[0].stacks, { "101": 99n, "102": 98n });
  assert.equal(timeline.frames[1].kind, "action");
  assert.equal(timeline.frames[1].actorId, "101");
  assert.deepEqual(timeline.frames[1].folded, ["101"]);
  assert.equal(timeline.frames[1].pot, 0n);
  assert.equal(timeline.frames[1].description, "Calling Station A folds");
  assert.equal(timeline.frames[2].isResult, true);
  assert.equal(timeline.frames[2].street, "result");
  assert.deepEqual(timeline.frames[2].stacks, { "101": 99n, "102": 101n });
  assert.equal(timeline.frames[2].pot, 3n);
  assert.equal(timeline.frames[2].description, "Calling Station B wins 1.5 BB");

  assert.deepEqual(timeline.streetBoundaries, [
    { street: "preflop", frameIndex: 0 },
    { street: "result", frameIndex: 2 },
  ]);
  assert.equal(previousFrameIndex(timeline, 0), null);
  assert.equal(nextFrameIndex(timeline, 0), 1);
  assert.equal(nextFrameIndex(timeline, 2), null);
  assert.equal(clampFrameIndex(timeline, -4), 0);
  assert.equal(clampFrameIndex(timeline, 99), 2);
  assert.equal(clampFrameIndex(timeline, Number.NaN), 0);
  assert.equal(previousStreetFrameIndex(timeline, 0), null);
  assert.equal(nextStreetFrameIndex(timeline, 0), 2);
  assert.equal(previousStreetFrameIndex(timeline, 1), null);
  assert.equal(nextStreetFrameIndex(timeline, 1), 2);
  assert.equal(previousStreetFrameIndex(timeline, 2), 0);
  assert.equal(nextStreetFrameIndex(timeline, 2), null);
  assert.equal(findStreetBoundary(timeline, "flop"), null);
});

test("check-down street reveals and small steps cover every public state", () => {
  const starting = stacks([["101", 0, "100"], ["102", 1, "100"]]);
  const finalStacks = stacks([["101", 0, "98"], ["102", 1, "102"]]);
  const events: HandEvent[] = [
    { type: "hand_started", hand_id: "2", button: "102" },
    { type: "blind_posted", player_id: "101", amount: "1", big: false },
    { type: "blind_posted", player_id: "102", amount: "2", big: true },
    { type: "action", player_id: "101", action: "call", paid: "1", total: null },
    { type: "action", player_id: "102", action: "check", paid: "0", total: null },
    { type: "street_advanced", street: "flop" },
    { type: "board_dealt", cards: ["As", "Kd", "Qc"] },
    { type: "action", player_id: "101", action: "check", paid: "0", total: null },
    { type: "action", player_id: "102", action: "check", paid: "0", total: null },
    { type: "street_advanced", street: "turn" },
    { type: "board_dealt", cards: ["As", "Kd", "Qc", "4h"] },
    { type: "action", player_id: "101", action: "check", paid: "0", total: null },
    { type: "action", player_id: "102", action: "check", paid: "0", total: null },
    { type: "street_advanced", street: "river" },
    { type: "board_dealt", cards: ["As", "Kd", "Qc", "4h", "8s"] },
    { type: "action", player_id: "101", action: "check", paid: "0", total: null },
    { type: "action", player_id: "102", action: "check", paid: "0", total: null },
    { type: "pot_awarded", amount: "4", winners: ["102"] },
    { type: "hand_completed", hand_id: "2" },
  ];
  const timeline = buildHandTimeline(hand(events, [{ amount: "4", winners: ["102"] }], starting, finalStacks, "102"), names);
  assert.equal(timeline.frames.length, 13);
  const boardFrames = timeline.frames.filter(frame => frame.kind === "board");
  assert.deepEqual(boardFrames.map(frame => frame.board.length), [3, 4, 5]);
  assert.deepEqual(boardFrames.map(frame => frame.street), ["flop", "turn", "river"]);
  assert.ok(boardFrames.every(frame => chipSum(frame.contributions) === 0n));
  assert.ok(boardFrames.every(frame => frame.description === ""));
  assert.equal(timeline.frames[1].pot, 0n);
  assert.deepEqual(timeline.frames[1].contributions, { "101": 2n, "102": 2n });
  assert.equal(timeline.frames[3].pot, 4n);
  assert.deepEqual(timeline.frames[3].contributions, { "101": 0n, "102": 0n });
  assert.deepEqual(timeline.streetBoundaries, [
    { street: "preflop", frameIndex: 0 },
    { street: "flop", frameIndex: 3 },
    { street: "turn", frameIndex: 6 },
    { street: "river", frameIndex: 9 },
    { street: "result", frameIndex: 12 },
  ]);
  assert.equal(nextStreetFrameIndex(timeline, 4), 6);
  assert.equal(previousStreetFrameIndex(timeline, 4), 0);
  assert.equal(nextStreetFrameIndex(timeline, 10), 12);
  assert.equal(previousStreetFrameIndex(timeline, 12), 9);
  assert.equal(findStreetBoundary(timeline, "turn"), 6);
  for (const frame of timeline.frames.filter(frame => !frame.isResult)) {
    assert.equal(chipSum(frame.stacks) + chipSum(frame.contributions) + frame.pot, 200n);
  }
  const result = timeline.frames[12];
  assert.equal(result.isResult, true);
  assert.equal(chipSum(result.stacks), 200n);
  assert.deepEqual(result.stacks, { "101": 98n, "102": 102n });
});

test("all-in runout, decorative events, unknown events, and split side pots replay deterministically", () => {
  const starting = stacks([["101", 0, "100"], ["102", 1, "100"], ["201", 2, "100"]]);
  const finalStacks = stacks([["101", 0, "99"], ["102", 1, "101"], ["201", 2, "100"]]);
  const awards: HandAward[] = [
    { amount: "3", winners: ["102", "201"] },
    { amount: "198", winners: ["102", "201"] },
  ];
  const events: HandEvent[] = [
    { type: "hand_started", hand_id: "3", button: "201" },
    { type: "blind_posted", player_id: "101", amount: "1", big: false },
    { type: "blind_posted", player_id: "102", amount: "2", big: true },
    { type: "cards_dealt", player_id: "101" },
    { type: "unknown_future_event", player_id: "101" },
    { type: "action", player_id: "201", action: "raise_to", paid: "10", total: "10" },
    { type: "action", player_id: "101", action: "fold", paid: "0", total: null },
    { type: "player_folded", player_id: "101" },
    { type: "action", player_id: "102", action: "all_in", paid: "98", total: null },
    { type: "player_all_in", player_id: "102" },
    { type: "action", player_id: "201", action: "call", paid: "90", total: null },
    { type: "street_advanced", street: "flop" },
    { type: "board_dealt", cards: ["2c", "7d", "Jh"] },
    { type: "street_advanced", street: "turn" },
    { type: "board_dealt", cards: ["2c", "7d", "Jh", "9s"] },
    { type: "street_advanced", street: "river" },
    { type: "board_dealt", cards: ["2c", "7d", "Jh", "9s", "Qs"] },
    { type: "pot_awarded", amount: "3", winners: ["102", "201"] },
    { type: "pot_awarded", amount: "198", winners: ["102", "201"] },
    { type: "hand_completed", hand_id: "3" },
  ];
  const timeline = buildHandTimeline(hand(events, awards, starting, finalStacks, "201"), names);
  assert.equal(timeline.frames.length, 9);
  assert.equal(timeline.frames[1].kind, "action");
  assert.equal(timeline.frames[1].description, "Aggressive 70 A raises to 5 BB");
  assert.deepEqual(timeline.frames[2].folded, ["101"]);
  assert.equal(timeline.frames[3].description, "Calling Station B moves all-in for 49 BB");
  assert.deepEqual(timeline.frames[3].allIn, ["102"]);
  assert.equal(timeline.frames[4].actorId, "201");
  assert.deepEqual(timeline.frames[4].contributions, { "101": 1n, "102": 100n, "201": 100n });
  assert.equal(timeline.frames[4].pot, 0n);
  assert.equal(timeline.frames[5].kind, "board");
  assert.equal(timeline.frames[5].street, "flop");
  assert.equal(timeline.frames[5].pot, 201n);
  assert.ok(chipSum(timeline.frames[5].contributions) === 0n);
  assert.equal(timeline.frames[6].board.length, 4);
  assert.equal(timeline.frames[8].isResult, true);
  assert.deepEqual(timeline.frames[8].winners, ["102", "201"]);
  assert.equal(timeline.frames[8].awards.length, 2);
  assert.equal(timeline.frames[8].pot, 201n);
  assert.deepEqual(timeline.frames[8].stacks, { "101": 99n, "102": 101n, "201": 100n });
  assert.equal(timeline.frames[8].description, "Calling Station B & Aggressive 70 A win 100.5 BB");
  for (const frame of timeline.frames.filter(frame => !frame.isResult)) {
    assert.equal(chipSum(frame.stacks) + chipSum(frame.contributions) + frame.pot, 300n);
  }
  assert.deepEqual(awardShares({ amount: "3", winners: ["102", "201"] }), [
    { playerId: "102", amount: 2n },
    { playerId: "201", amount: 1n },
  ]);
  assert.deepEqual(awardShares({ amount: "198", winners: ["102", "201"] }), [
    { playerId: "102", amount: 99n },
    { playerId: "201", amount: 99n },
  ]);
  assert.equal(parseChips("0007"), 7n);
  assert.equal(parseChips("-1"), 0n);
  assert.equal(actionLabel("raise_to"), "Raise");
  assert.equal(actionLabel("all_in"), "All-in");
  assert.equal(actionLabel("fold"), "Fold");
});

test("shows hole cards and moves pending bets into the pot on the next street", () => {
  const starting = stacks([["101", 0, "100"], ["102", 1, "100"]]);
  const finalStacks = stacks([["101", 0, "95"], ["102", 1, "105"]]);
  const events: HandEvent[] = [
    { type: "hand_started", hand_id: "9", button: "101" },
    { type: "blind_posted", player_id: "101", amount: "1", big: false },
    { type: "blind_posted", player_id: "102", amount: "2", big: true },
    { type: "action", player_id: "101", action: "bet", paid: "9", total: "10" },
    { type: "action", player_id: "102", action: "call", paid: "8", total: null },
    { type: "street_advanced", street: "flop" },
    { type: "board_dealt", cards: ["As", "Kd", "Qc"] },
    { type: "action", player_id: "101", action: "check", paid: "0", total: null },
    { type: "action", player_id: "102", action: "check", paid: "0", total: null },
    { type: "pot_awarded", amount: "20", winners: ["102"] },
    { type: "hand_completed", hand_id: "9" },
  ];
  const detail: HandDetail = {
    ...hand(events, [{ amount: "20", winners: ["102"] }], starting, finalStacks),
    hole_cards: [
      { player_id: "101", cards: ["Ah", "Ad"] },
      { player_id: "102", cards: ["Ks", "Kh"] },
    ],
  };
  const timeline = buildHandTimeline(detail, names);
  assert.deepEqual(timeline.holeCards, { "101": ["Ah", "Ad"], "102": ["Ks", "Kh"] });
  assert.equal(timeline.frames[0].description, "Preflop start · Calling Station A small blind 0.5 BB · Calling Station B big blind 1 BB");
  assert.equal(timeline.frames[1].description, "Calling Station A bets 5 BB");
  assert.deepEqual(timeline.frames[1].contributions, { "101": 10n, "102": 2n });
  assert.equal(timeline.frames[1].pot, 0n);
  assert.deepEqual(timeline.frames[2].contributions, { "101": 10n, "102": 10n });
  assert.equal(timeline.frames[2].pot, 0n);
  assert.equal(timeline.frames[3].kind, "board");
  assert.equal(timeline.frames[3].description, "");
  assert.deepEqual(timeline.frames[3].contributions, { "101": 0n, "102": 0n });
  assert.equal(timeline.frames[3].pot, 20n);
  assert.equal(timeline.frames[5].pot, 20n);
});

test("formats stacks in big blinds and sorts hands by pot size", () => {
  assert.equal(formatBigBlinds(10n, 2n), "5 BB");
  assert.equal(formatBigBlinds("100", "2"), "50 BB");
  assert.equal(formatBigBlinds(101n, 2n), "50.5 BB");
  assert.equal(formatBigBlinds(1n, 3n), "0.33 BB");
  assert.equal(formatBigBlinds(0n, 2n), "0 BB");
  assert.equal(formatBigBlinds(10n, 0n), "10 BB");
  assert.equal(formatBigBlinds("-4", "2"), "-2 BB");
  assert.equal(formatBigBlinds("-3", "2"), "-1.5 BB");
  assert.equal(formatBigBlindValue("4", "2"), "2");
  assert.equal(formatBigBlindValue("5", "2"), "2.5");
  assert.equal(formatBigBlindValue("-1", "2"), "-0.5");
  assert.deepEqual(parseBigBlindsToChips("2.5", "2"), { ok: true, chips: 5n });
  assert.deepEqual(parseBigBlindsToChips("0.5", 2n), { ok: true, chips: 1n });
  assert.deepEqual(parseBigBlindsToChips("4.25", "2"), { ok: false, error: "precision" });
  assert.deepEqual(parseBigBlindsToChips("-1", "2"), { ok: false, error: "format" });
  assert.deepEqual(parseBigBlindsToChips("abc", "2"), { ok: false, error: "format" });
  const summaries = [
    { hand_number: 1, hand_id: "1", uuid: "00000000-0000-4000-8000-000000000001", button_player_id: "101", board: [], awards: [], pot: "4" },
    { hand_number: 2, hand_id: "2", uuid: "00000000-0000-4000-8000-000000000002", button_player_id: "101", board: [], awards: [], pot: "40" },
    { hand_number: 3, hand_id: "3", uuid: "00000000-0000-4000-8000-000000000003", button_player_id: "101", board: [], awards: [], pot: "10" },
  ];
  assert.deepEqual(sortHandSummaries(summaries, "hand_number").map(hand => hand.hand_number), [1, 2, 3]);
  assert.deepEqual(sortHandSummaries(summaries, "pot").map(hand => hand.hand_number), [2, 3, 1]);
  assert.deepEqual(sortHandSummaries(summaries, "pot").map(hand => hand.pot), ["40", "10", "4"]);
});
