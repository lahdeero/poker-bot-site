import type { HandAward, HandDetail, HandEvent, HandStack, HandSummary } from "../api";
import type { TableAction, TableBlind, TableFrame, TableFrameKind, TableModel, TableStreet } from "../poker/tableModel";

export type StreetName = "preflop" | "flop" | "turn" | "river";
export type TimelineStreet = TableStreet;
export type FrameKind = TableFrameKind;

export type FrameBlind = TableBlind;
export type FrameAction = TableAction;
export type HandFrame = TableFrame;
export type TableFrameAlias = TableFrame;

export type StreetBoundary = { street: TimelineStreet; frameIndex: number };

export type HandTimeline = {
  hand: HandDetail;
  players: HandStack[];
  frames: TableFrame[];
  streetBoundaries: StreetBoundary[];
  buttonPlayerId: string;
  smallBlind: bigint;
  bigBlind: bigint;
  holeCards: Record<string, string[]>;
};

export function tableModelFromTimeline(timeline: HandTimeline, frame: TableFrame, names: Record<string, string> = {}): TableModel {
  return {
    players: timeline.players.map(player => ({
      playerId: player.player_id,
      seat: player.seat,
      name: names[player.player_id] ?? `Player ${player.player_id}`,
    })),
    buttonPlayerId: timeline.buttonPlayerId,
    smallBlind: timeline.smallBlind,
    bigBlind: timeline.bigBlind,
    holeCards: timeline.holeCards,
    frame,
  };
}

const STREETS: StreetName[] = ["preflop", "flop", "turn", "river"];

export function parseChips(value: string | null | undefined): bigint {
  if (!value || !/^\d+$/.test(value)) return 0n;
  return BigInt(value);
}

function parseSignedChips(value: bigint | string): bigint {
  if (typeof value === "bigint") return value;
  return /^-?\d+$/.test(value) ? BigInt(value) : 0n;
}

export function formatBigBlindValue(value: bigint | string, bigBlind: bigint | string): string {
  const chips = parseSignedChips(value);
  const blind = typeof bigBlind === "bigint" ? bigBlind : parseChips(bigBlind);
  if (chips < 0n) return "-" + formatBigBlindValue(-chips, blind);
  if (blind <= 0n) return chips.toString();
  const whole = chips / blind;
  const remainder = chips % blind;
  if (remainder === 0n) return whole.toString();
  let rounded = (remainder * 100n + blind / 2n) / blind;
  let units = whole;
  if (rounded >= 100n) {
    units += 1n;
    rounded -= 100n;
  }
  if (rounded === 0n) return units.toString();
  const fraction = rounded.toString().padStart(2, "0").replace(/0+$/, "");
  return `${units.toString()}.${fraction}`;
}

export function formatBigBlinds(value: bigint | string, bigBlind: bigint | string): string {
  return `${formatBigBlindValue(value, bigBlind)} BB`;
}

export type BigBlindParseResult = { ok: true; chips: bigint } | { ok: false; error: "format" | "precision" };

export function parseBigBlindsToChips(raw: string, bigBlind: bigint | string): BigBlindParseResult {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 32 || !/^\d+(?:\.\d+)?$/.test(trimmed)) return { ok: false, error: "format" };
  const blind = typeof bigBlind === "bigint" ? bigBlind : parseChips(bigBlind);
  if (blind <= 0n) return { ok: false, error: "precision" };
  const [wholePart, fractionPart = ""] = trimmed.split(".");
  const scale = 10n ** BigInt(fractionPart.length);
  const numerator = BigInt(wholePart) * scale + BigInt(fractionPart || "0");
  const product = numerator * blind;
  if (product % scale !== 0n) return { ok: false, error: "precision" };
  return { ok: true, chips: product / scale };
}

export type HandSortMode = "hand_number" | "pot";

export function sortHandSummaries(summaries: HandSummary[], mode: HandSortMode): HandSummary[] {
  if (mode === "hand_number") return [...summaries].sort((left, right) => left.hand_number - right.hand_number);
  return [...summaries].sort((left, right) => {
    const leftPot = parseChips(left.pot);
    const rightPot = parseChips(right.pot);
    if (leftPot !== rightPot) return leftPot > rightPot ? -1 : 1;
    return left.hand_number - right.hand_number;
  });
}

function streetFrom(value: string | undefined, fallback: StreetName): StreetName {
  return value && (STREETS as string[]).includes(value) ? (value as StreetName) : fallback;
}

function capitalise(value: string): string {
  return value.charAt(0).toUpperCase() + value.slice(1);
}

function addChips(current: bigint, delta: bigint): bigint {
  const next = current + delta;
  return next < 0n ? 0n : next;
}

export function awardShares(award: HandAward): { playerId: string; amount: bigint }[] {
  const total = parseChips(award.amount);
  const winners = award.winners ?? [];
  if (!winners.length) return [];
  const count = BigInt(winners.length);
  const share = total / count;
  const remainder = total % count;
  return winners.map((playerId, index) => ({
    playerId,
    amount: share + (BigInt(index) < remainder ? 1n : 0n),
  }));
}

export function actionLabel(kind: string): string {
  switch (kind) {
    case "fold":
      return "Fold";
    case "check":
      return "Check";
    case "call":
      return "Call";
    case "bet":
      return "Bet";
    case "raise_to":
      return "Raise";
    case "all_in":
      return "All-in";
    default:
      return capitalise(kind.replaceAll("_", " "));
  }
}

function actionDescription(action: FrameAction, contribution: bigint, nameOf: (id: string) => string, bigBlind: bigint): string {
  const name = nameOf(action.playerId);
  const paid = formatBigBlinds(action.paid, bigBlind);
  const total = formatBigBlinds(action.total ?? contribution, bigBlind);
  switch (action.kind) {
    case "fold":
      return `${name} folds`;
    case "check":
      return `${name} checks`;
    case "call":
      return action.paid > 0n ? `${name} calls ${paid}` : `${name} calls`;
    case "bet":
      return `${name} bets ${total}`;
    case "raise_to":
      return `${name} raises to ${total}`;
    case "all_in":
      return action.paid > 0n ? `${name} moves all-in for ${paid}` : `${name} moves all-in`;
    default:
      return `${name} ${action.kind.replaceAll("_", " ")}`;
  }
}

function resultDescription(awards: HandAward[], total: bigint, nameOf: (id: string) => string, bigBlind: bigint): string {
  if (!awards.length) return "Hand completed";
  const names = [...new Set(awards.flatMap(award => award.winners))];
  if (awards.length === 1 && awards[0].winners.length === 1) {
    return `${nameOf(awards[0].winners[0])} wins ${formatBigBlinds(awards[0].amount, bigBlind)}`;
  }
  return `${names.map(nameOf).join(" & ")} win${names.length > 1 ? "" : "s"} ${formatBigBlinds(total, bigBlind)}`;
}

export function buildHandTimeline(hand: HandDetail, names: Record<string, string> = {}): HandTimeline {
  const nameOf = (id: string) => names[id] ?? `Player ${id}`;
  const smallBlind = parseChips(hand.small_blind);
  const bigBlind = parseChips(hand.big_blind);
  const playerMap = new Map<string, HandStack>();
  for (const entry of hand.starting_stacks ?? []) playerMap.set(entry.player_id, entry);
  for (const entry of hand.final_stacks ?? []) {
    if (!playerMap.has(entry.player_id)) playerMap.set(entry.player_id, { ...entry, stack: "0" });
  }
  const players = [...playerMap.values()].sort((a, b) => a.seat - b.seat);
  const stacks: Record<string, bigint> = {};
  const contributions: Record<string, bigint> = {};
  for (const player of players) {
    const starting = hand.starting_stacks?.find(entry => entry.player_id === player.player_id);
    stacks[player.player_id] = parseChips(starting?.stack ?? "0");
    contributions[player.player_id] = 0n;
  }
  const finalStacks = new Map<string, bigint>();
  for (const entry of hand.final_stacks ?? []) finalStacks.set(entry.player_id, parseChips(entry.stack));
  const holeCards: Record<string, string[]> = {};
  for (const entry of hand.hole_cards ?? []) {
    if (!entry.player_id || !Array.isArray(entry.cards)) continue;
    holeCards[entry.player_id] = entry.cards.filter(card => typeof card === "string").slice(0, 2);
  }
  for (const event of hand.events ?? []) {
    if (event.type !== "cards_dealt" || !event.player_id || !Array.isArray(event.hole_cards)) continue;
    if (!holeCards[event.player_id]) holeCards[event.player_id] = event.hole_cards.filter(card => typeof card === "string").slice(0, 2);
  }

  const frames: HandFrame[] = [];
  const folded = new Set<string>();
  const allIn = new Set<string>();
  const blinds: FrameBlind[] = [];
  let board: string[] = [];
  let pot = 0n;
  let street: StreetName = "preflop";
  let pendingStreet = false;
  const collectedAwards: HandAward[] = [];
  let resultPushed = false;

  const snapshot = (fields: Partial<HandFrame> & Pick<HandFrame, "kind" | "description">): HandFrame => {
    const frame: HandFrame = {
      index: frames.length,
      kind: fields.kind,
      street: fields.street ?? street,
      board: fields.board ?? [...board],
      stacks: fields.stacks ?? { ...stacks },
      contributions: fields.contributions ?? { ...contributions },
      pot: fields.pot ?? pot,
      folded: fields.folded ?? players.map(player => player.player_id).filter(id => folded.has(id)),
      allIn: fields.allIn ?? players.map(player => player.player_id).filter(id => allIn.has(id)),
      blinds: fields.blinds ?? [...blinds],
      actorId: fields.actorId ?? null,
      action: fields.action ?? null,
      awards: fields.awards ?? [],
      winners: fields.winners ?? [],
      isResult: fields.isResult ?? false,
      boardDealt: fields.boardDealt ?? false,
      description: fields.description,
    };
    frames.push(frame);
    return frame;
  };

  const decorateLastFrame = () => {
    const last = frames[frames.length - 1];
    if (!last || last.isResult) return;
    last.folded = players.map(player => player.player_id).filter(id => folded.has(id));
    last.allIn = players.map(player => player.player_id).filter(id => allIn.has(id));
  };

  const applyBlind = (event: HandEvent) => {
    const playerId = event.player_id;
    if (!playerId) return;
    const amount = parseChips(event.amount);
    stacks[playerId] = addChips(stacks[playerId] ?? 0n, -amount);
    contributions[playerId] = (contributions[playerId] ?? 0n) + amount;
    blinds.push({ playerId, amount, big: Boolean(event.big) });
  };

  const collectBets = () => {
    for (const player of players) {
      const id = player.player_id;
      const amount = contributions[id] ?? 0n;
      if (amount > 0n) {
        pot += amount;
        contributions[id] = 0n;
      }
    }
  };

  const events = hand.events ?? [];
  let cursor = 0;
  const stepEvents = new Set(["action", "street_advanced", "board_dealt", "player_folded", "player_all_in", "pot_awarded", "hand_completed"]);
  while (cursor < events.length) {
    const event = events[cursor];
    if (stepEvents.has(event.type)) break;
    if (event.type === "blind_posted") applyBlind(event);
    cursor += 1;
  }
  const blindSummary = blinds.length
    ? blinds.map(blind => `${nameOf(blind.playerId)} ${blind.big ? "big" : "small"} blind ${formatBigBlinds(blind.amount, bigBlind)}`).join(" · ")
    : "No blinds posted";
  snapshot({ kind: "preflop_start", street: "preflop", description: `Preflop start · ${blindSummary}` });

  const finaliseResult = (awards: HandAward[]) => {
    if (resultPushed) return;
    const resolvedAwards = awards.length ? awards : hand.awards ?? [];
    let resultStacks: Record<string, bigint> = { ...stacks };
    if (finalStacks.size) {
      resultStacks = {};
      for (const player of players) {
        const id = player.player_id;
        resultStacks[id] = finalStacks.has(id) ? finalStacks.get(id)! : (stacks[id] ?? 0n);
      }
    } else {
      for (const award of resolvedAwards) {
        for (const share of awardShares(award)) {
          resultStacks[share.playerId] = addChips(resultStacks[share.playerId] ?? 0n, share.amount);
        }
      }
    }
    const totalAwarded = resolvedAwards.reduce((sum, award) => sum + parseChips(award.amount), 0n);
    const pendingBets = players.reduce((sum, player) => sum + (contributions[player.player_id] ?? 0n), 0n);
    const finalPot = totalAwarded > 0n ? totalAwarded : pot + pendingBets;
    const winners = [...new Set(resolvedAwards.flatMap(award => award.winners))];
    const resultBoard = board.length ? [...board] : hand.board ? [...hand.board] : [];
    const zeroContributions: Record<string, bigint> = {};
    for (const player of players) zeroContributions[player.player_id] = 0n;
    snapshot({
      kind: "result",
      street: "result",
      board: resultBoard,
      stacks: resultStacks,
      contributions: zeroContributions,
      pot: finalPot,
      awards: resolvedAwards,
      winners,
      isResult: true,
      description: resultDescription(resolvedAwards, finalPot, nameOf, bigBlind),
    });
    resultPushed = true;
  };

  for (; cursor < events.length; cursor += 1) {
    const event = events[cursor];
    switch (event.type) {
      case "blind_posted": {
        applyBlind(event);
        break;
      }
      case "action": {
        const playerId = event.player_id;
        if (!playerId) break;
        const kind = event.action ?? "action";
        const paid = parseChips(event.paid);
        const total = event.total === null || event.total === undefined ? null : parseChips(event.total);
        stacks[playerId] = addChips(stacks[playerId] ?? 0n, -paid);
        contributions[playerId] = (contributions[playerId] ?? 0n) + paid;
        if (kind === "fold") folded.add(playerId);
        if (kind === "all_in") allIn.add(playerId);
        while (cursor + 1 < events.length) {
          const next = events[cursor + 1];
          if ((next.type === "player_folded" || next.type === "player_all_in") && next.player_id === playerId) {
            if (next.type === "player_folded") folded.add(playerId);
            else allIn.add(playerId);
            cursor += 1;
          } else break;
        }
        if (stacks[playerId] === 0n && kind !== "fold") allIn.add(playerId);
        const action: FrameAction = { kind, playerId, paid, total };
        snapshot({
          kind: "action",
          street,
          actorId: playerId,
          action,
          description: actionDescription(action, contributions[playerId] ?? 0n, nameOf, bigBlind),
        });
        break;
      }
      case "player_folded": {
        if (event.player_id) folded.add(event.player_id);
        decorateLastFrame();
        break;
      }
      case "player_all_in": {
        if (event.player_id) allIn.add(event.player_id);
        decorateLastFrame();
        break;
      }
      case "street_advanced": {
        street = streetFrom(event.street, street);
        collectBets();
        pendingStreet = true;
        break;
      }
      case "board_dealt": {
        if (pendingStreet) {
          collectBets();
          pendingStreet = false;
        }
        if (event.cards) board = event.cards.slice(0, 5);
        snapshot({
          kind: "board",
          street,
          board: [...board],
          boardDealt: true,
          description: "",
        });
        break;
      }
      case "pot_awarded": {
        collectedAwards.push({ amount: event.amount ?? "0", winners: event.winners ?? [] });
        break;
      }
      case "hand_completed": {
        finaliseResult(collectedAwards);
        break;
      }
      default:
        break;
    }
  }
  if (!resultPushed && (collectedAwards.length || (hand.awards?.length ?? 0))) {
    finaliseResult(collectedAwards.length ? collectedAwards : hand.awards ?? []);
  }

  const streetBoundaries: StreetBoundary[] = [{ street: "preflop", frameIndex: 0 }];
  for (const target of ["flop", "turn", "river"] as StreetName[]) {
    const boardFrame = frames.find(frame => frame.kind === "board" && frame.street === target);
    if (boardFrame) streetBoundaries.push({ street: target, frameIndex: boardFrame.index });
  }
  const resultFrame = frames.find(frame => frame.isResult);
  if (resultFrame) streetBoundaries.push({ street: "result", frameIndex: resultFrame.index });

  return {
    hand,
    players,
    frames,
    streetBoundaries,
    buttonPlayerId: hand.button_player_id,
    smallBlind,
    bigBlind,
    holeCards,
  };
}

export function clampFrameIndex(timeline: HandTimeline, index: number): number {
  if (!timeline.frames.length) return 0;
  if (!Number.isFinite(index)) return 0;
  return Math.max(0, Math.min(timeline.frames.length - 1, Math.trunc(index)));
}

export function previousFrameIndex(timeline: HandTimeline, index: number): number | null {
  if (!timeline.frames.length) return null;
  return index > 0 ? index - 1 : null;
}

export function nextFrameIndex(timeline: HandTimeline, index: number): number | null {
  return index < timeline.frames.length - 1 ? index + 1 : null;
}

function boundaryPosition(timeline: HandTimeline, frameIndex: number): number {
  let position = 0;
  for (let index = 0; index < timeline.streetBoundaries.length; index += 1) {
    if (timeline.streetBoundaries[index].frameIndex <= frameIndex) position = index;
    else break;
  }
  return position;
}

export function previousStreetFrameIndex(timeline: HandTimeline, frameIndex: number): number | null {
  const position = boundaryPosition(timeline, frameIndex);
  return position > 0 ? timeline.streetBoundaries[position - 1].frameIndex : null;
}

export function nextStreetFrameIndex(timeline: HandTimeline, frameIndex: number): number | null {
  const position = boundaryPosition(timeline, frameIndex);
  return position < timeline.streetBoundaries.length - 1 ? timeline.streetBoundaries[position + 1].frameIndex : null;
}

export function findStreetBoundary(timeline: HandTimeline, street: TimelineStreet): number | null {
  return timeline.streetBoundaries.find(boundary => boundary.street === street)?.frameIndex ?? null;
}

export function currentStreetLabel(frame: HandFrame): string {
  return frame.street === "result" ? "Result" : capitalise(frame.street);
}
