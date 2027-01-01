import type { HandAward, PlayState } from "../api";
import { formatBigBlinds, parseChips } from "../hand/timeline.ts";
import type { TableBlind, TableFrame, TableModel, TableStreet } from "../poker/tableModel";

const ACTIVE_STREETS: TableStreet[] = ["preflop", "flop", "turn", "river"];

function activeStreet(value: string): TableStreet {
  return (ACTIVE_STREETS as string[]).includes(value) ? (value as TableStreet) : "preflop";
}

function resultDescription(awards: HandAward[], winners: string[], total: bigint, nameOf: (id: string) => string, bigBlind: bigint): string {
  if (!awards.length && !winners.length) return "Hand completed";
  const names = winners.length ? winners : [...new Set(awards.flatMap(award => award.winners))];
  if (awards.length === 1 && awards[0].winners.length === 1) return `${nameOf(awards[0].winners[0])} wins ${formatBigBlinds(awards[0].amount, bigBlind)}`;
  return `${names.map(nameOf).join(" & ")} win${names.length > 1 ? "" : "s"} ${formatBigBlinds(total, bigBlind)}`;
}

function blindsFromActions(play: PlayState): TableBlind[] {
  return play.actions
    .filter(action => action.kind === "post_small_blind" || action.kind === "post_big_blind")
    .map(action => ({ playerId: action.player_id, amount: parseChips(action.total), big: action.kind === "post_big_blind" }));
}

export function buildLiveTableModel(play: PlayState, names: Record<string, string> = {}): TableModel {
  const smallBlind = parseChips(play.small_blind);
  const bigBlind = parseChips(play.big_blind);
  const players = [...play.players].sort((left, right) => left.seat - right.seat);
  const nameOf = (id: string) => names[id] ?? players.find(player => player.player_id === id)?.name ?? `Player ${id}`;
  const tablePlayers = players.map(player => ({ playerId: player.player_id, seat: player.seat, name: nameOf(player.player_id) }));
  const folded = players.filter(player => player.folded).map(player => player.player_id);
  const allIn = players.filter(player => player.all_in).map(player => player.player_id);
  const blinds = blindsFromActions(play);
  const holeCards: Record<string, string[]> = {};
  if (play.result) {
    for (const entry of play.result.hole_cards ?? []) {
      if (Array.isArray(entry.cards)) holeCards[entry.player_id] = entry.cards.slice(0, 2);
    }
    if (!holeCards[play.human_player_id]?.length && play.hero?.hole_cards?.length) {
      holeCards[play.human_player_id] = play.hero.hole_cards.slice(0, 2);
    }
  } else if (play.hero?.hole_cards?.length) {
    holeCards[play.hero.player_id] = play.hero.hole_cards.slice(0, 2);
  }

  let frame: TableFrame;
  if (play.result) {
    const result = play.result;
    const finalStacks = new Map((result.final_stacks ?? []).map(entry => [entry.player_id, entry.stack]));
    const stacks: Record<string, bigint> = {};
    for (const player of players) stacks[player.player_id] = parseChips(finalStacks.get(player.player_id) ?? player.stack);
    const contributions: Record<string, bigint> = {};
    for (const player of players) contributions[player.player_id] = 0n;
    const awards = result.awards ?? [];
    const total = awards.reduce((sum, award) => sum + parseChips(award.amount), 0n);
    const pot = total > 0n ? total : parseChips(play.pot);
    const winners = result.winners?.length ? result.winners : [...new Set(awards.flatMap(award => award.winners))];
    const board = result.board?.length ? result.board.slice(0, 5) : play.board.slice(0, 5);
    frame = {
      index: 0,
      kind: "result",
      street: "result",
      board,
      stacks,
      contributions,
      pot,
      folded,
      allIn,
      blinds,
      actorId: null,
      action: null,
      awards,
      winners,
      isResult: true,
      boardDealt: board.length > 0,
      description: resultDescription(awards, winners, pot, nameOf, bigBlind),
    };
  } else {
    const street = activeStreet(play.street);
    const board = play.board.slice(0, 5);
    const stacks: Record<string, bigint> = {};
    const contributions: Record<string, bigint> = {};
    for (const player of players) {
      stacks[player.player_id] = parseChips(player.stack);
      contributions[player.player_id] = parseChips(player.street_contribution);
    }
    const streetTotal = Object.values(contributions).reduce((sum, amount) => sum + amount, 0n);
    const reportedPot = parseChips(play.pot);
    const pot = reportedPot >= streetTotal ? reportedPot - streetTotal : 0n;
    const hasAction = play.actions.some(action => action.kind !== "post_small_blind" && action.kind !== "post_big_blind");
    frame = {
      index: 0,
      kind: board.length === 0 && !hasAction ? "preflop_start" : "action",
      street,
      board,
      stacks,
      contributions,
      pot,
      folded,
      allIn,
      blinds,
      actorId: play.actor_player_id ?? (play.turn ? play.human_player_id : null),
      action: null,
      awards: [],
      winners: [],
      isResult: false,
      boardDealt: board.length > 0,
      description: "",
    };
  }

  return {
    players: tablePlayers,
    buttonPlayerId: play.button_player_id,
    smallBlind,
    bigBlind,
    holeCards,
    frame,
  };
}

export function liveActionFrames(play: PlayState): TableFrame[] {
  const players = [...play.players].sort((left, right) => left.seat - right.seat);
  const stacks: Record<string, bigint> = {};
  const contributions: Record<string, bigint> = {};
  for (const player of players) {
    stacks[player.player_id] = parseChips(player.stack);
    contributions[player.player_id] = parseChips(player.street_contribution);
  }
  const reportedPot = parseChips(play.pot);
  const streetTotal = Object.values(contributions).reduce((sum, amount) => sum + amount, 0n);
  const pot = reportedPot >= streetTotal ? reportedPot - streetTotal : 0n;
  const base = {
    board: play.board.slice(0, 5),
    stacks,
    contributions,
    pot,
    folded: players.filter(player => player.folded).map(player => player.player_id),
    allIn: players.filter(player => player.all_in).map(player => player.player_id),
    blinds: blindsFromActions(play),
    awards: [] as HandAward[],
    winners: [] as string[],
    isResult: false,
    boardDealt: play.board.length > 0,
    description: "",
  };
  const frames: TableFrame[] = [{
    ...base,
    index: 0,
    kind: "preflop_start",
    street: "preflop",
    actorId: null,
    action: null,
  }];
  for (const action of play.actions) {
    if (action.kind === "post_small_blind" || action.kind === "post_big_blind") continue;
    frames.push({
      ...base,
      index: frames.length,
      kind: "action",
      street: activeStreet(action.street),
      actorId: action.player_id,
      action: {
        kind: action.kind,
        playerId: action.player_id,
        paid: 0n,
        total: action.total ? parseChips(action.total) : null,
      },
    });
  }
  return frames;
}
