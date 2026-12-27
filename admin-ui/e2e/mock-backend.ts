import type { Page } from "@playwright/test";

export interface MockHand {
  summary: Record<string, unknown>;
  detail: Record<string, unknown>;
}

export interface MockBffOptions {
  game: Record<string, unknown>;
  participants: Record<string, unknown>[];
  bots: Record<string, unknown>[];
  botDetails?: Record<string, Record<string, unknown>>;
  hands: MockHand[];
  partial?: boolean;
  failListTimes?: number;
  playState?: Record<string, unknown>;
}

export interface MockBffController {
  addHand(hand: MockHand): void;
  emitHandCompleted(hand: MockHand): Promise<void>;
  emit(message: Record<string, unknown>): Promise<void>;
  closeSocket(): Promise<void>;
  setPlayState(state: Record<string, unknown>): void;
  requests: { type: string; payload: Record<string, unknown> }[];
  options: MockBffOptions;
}

const RANKS = ["2", "3", "4", "5", "6", "7", "8", "9", "T", "J", "Q", "K", "A"];
const SUITS = ["s", "h", "d", "c"];

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

export function mockHandUuid(handNumber: number): string {
  return `00000000-0000-4000-8000-${String(handNumber).padStart(12, "0")}`;
}

function boardForHand(handNumber: number): string[] {
  return Array.from({ length: 5 }, (_, index) => `${RANKS[(handNumber * 3 + index * 2) % RANKS.length]}${SUITS[(handNumber + index) % SUITS.length]}`);
}

export function makeShowdownHand(handNumber: number, options: { winner?: "101" | "102"; board?: string[]; withPrivateFields?: boolean } = {}): MockHand {
  const winner = options.winner ?? (handNumber % 2 === 0 ? "101" : "102");
  const board = options.board ?? boardForHand(handNumber);
  const starting_stacks = [
    { player_id: "101", seat: 0, stack: "100" },
    { player_id: "102", seat: 1, stack: "100" },
  ];
  const final_stacks = [
    { player_id: "101", seat: 0, stack: winner === "101" ? "102" : "98" },
    { player_id: "102", seat: 1, stack: winner === "102" ? "102" : "98" },
  ];
  const cardsDealt = options.withPrivateFields
    ? [{ type: "cards_dealt", player_id: "101", hole_cards: ["As", "Ah"] }, { type: "cards_dealt", player_id: "102" }]
    : [{ type: "cards_dealt", player_id: "101" }, { type: "cards_dealt", player_id: "102" }];
  const holeCards = [
    { player_id: "101", cards: ["Qs", "Qh"] },
    { player_id: "102", cards: ["Jd", "Jc"] },
  ];
  const events = [
    { type: "hand_started", hand_id: String(handNumber), button: "101" },
    { type: "blind_posted", player_id: "101", amount: "1", big: false },
    { type: "blind_posted", player_id: "102", amount: "2", big: true },
    ...cardsDealt,
    { type: "action", player_id: "101", action: "call", paid: "1", total: null },
    { type: "action", player_id: "102", action: "check", paid: "0", total: null },
    { type: "street_advanced", street: "flop" },
    { type: "board_dealt", cards: board.slice(0, 3) },
    { type: "action", player_id: "101", action: "check", paid: "0", total: null },
    { type: "action", player_id: "102", action: "check", paid: "0", total: null },
    { type: "street_advanced", street: "turn" },
    { type: "board_dealt", cards: board.slice(0, 4) },
    { type: "action", player_id: "101", action: "check", paid: "0", total: null },
    { type: "action", player_id: "102", action: "check", paid: "0", total: null },
    { type: "street_advanced", street: "river" },
    { type: "board_dealt", cards: board.slice(0, 5) },
    { type: "action", player_id: "101", action: "check", paid: "0", total: null },
    { type: "action", player_id: "102", action: "check", paid: "0", total: null },
    { type: "pot_awarded", amount: "4", winners: [winner] },
    { type: "hand_completed", hand_id: String(handNumber) },
  ];
  const awards = [{ amount: "4", winners: [winner] }];
  const uuid = mockHandUuid(handNumber);
  const summary = {
    hand_number: handNumber,
    hand_id: String(handNumber),
    uuid,
    button_player_id: "101",
    board,
    awards,
    pot: "4",
    final_stacks,
  };
  const detail = {
    hand_number: handNumber,
    hand_id: String(handNumber),
    uuid,
    button_player_id: "101",
    small_blind: "1",
    big_blind: "2",
    starting_stacks,
    board,
    events,
    awards,
    final_stacks,
    hole_cards: holeCards,
  };
  return { summary, detail };
}

export function makeFoldHand(handNumber: number): MockHand {
  const starting_stacks = [
    { player_id: "101", seat: 0, stack: "100" },
    { player_id: "102", seat: 1, stack: "100" },
  ];
  const final_stacks = [
    { player_id: "101", seat: 0, stack: "99" },
    { player_id: "102", seat: 1, stack: "101" },
  ];
  const events = [
    { type: "hand_started", hand_id: String(handNumber), button: "101" },
    { type: "blind_posted", player_id: "101", amount: "1", big: false },
    { type: "blind_posted", player_id: "102", amount: "2", big: true },
    { type: "action", player_id: "101", action: "fold", paid: "0", total: null },
    { type: "player_folded", player_id: "101" },
    { type: "pot_awarded", amount: "3", winners: ["102"] },
    { type: "hand_completed", hand_id: String(handNumber) },
  ];
  const awards = [{ amount: "3", winners: ["102"] }];
  const uuid = mockHandUuid(handNumber);
  return {
    summary: {
      hand_number: handNumber,
      hand_id: String(handNumber),
      uuid,
      button_player_id: "101",
      board: [],
      awards,
      pot: "3",
      final_stacks,
    },
    detail: {
      hand_number: handNumber,
      hand_id: String(handNumber),
      uuid,
      button_player_id: "101",
      small_blind: "1",
      big_blind: "2",
      starting_stacks,
      board: [],
      events,
      awards,
      final_stacks,
      hole_cards: [
        { player_id: "101", cards: ["9c", "9d"] },
        { player_id: "102", cards: ["8h", "8s"] },
      ],
    },
  };
}

function handCompletedEvent(gameId: string, hand: MockHand): Record<string, unknown> {
  const detail = hand.detail as {
    hand_number: number;
    hand_id: string;
    uuid: string;
    button_player_id: string;
    events: unknown[];
    awards: unknown[];
    final_stacks: { player_id: string; stack: string }[];
  };
  return {
    protocol_version: 1,
    type: "hand.completed",
    game_id: gameId,
    hand_number: detail.hand_number,
    hand_id: detail.hand_id,
    uuid: detail.uuid,
    button_player_id: detail.button_player_id,
    events: detail.events,
    awards: detail.awards,
    stacks: detail.final_stacks.map(entry => ({ player_id: entry.player_id, stack: entry.stack })),
  };
}

function listHands(options: MockBffOptions, payload: Record<string, unknown>) {
  const all = [...options.hands].map(hand => hand.summary).sort((left, right) => Number(left.hand_number) - Number(right.hand_number));
  const rawLimit = typeof payload.limit === "number" ? Math.trunc(payload.limit) : 50;
  const limit = Math.min(100, Math.max(1, rawLimit));
  const before = typeof payload.before_hand_number === "number" ? payload.before_hand_number : undefined;
  const after = typeof payload.after_hand_number === "number" ? payload.after_hand_number : undefined;
  let rows: Record<string, unknown>[];
  let hasOlder = false;
  let hasNewer = false;
  if (before !== undefined) {
    const candidates = all.filter(hand => Number(hand.hand_number) < before);
    rows = candidates.slice(-limit);
    hasOlder = candidates.length > rows.length;
    hasNewer = rows.length
      ? all.some(hand => Number(hand.hand_number) > Number(rows[rows.length - 1].hand_number))
      : all.some(hand => Number(hand.hand_number) >= before);
  } else if (after !== undefined) {
    const candidates = all.filter(hand => Number(hand.hand_number) > after);
    rows = candidates.slice(0, limit);
    hasNewer = candidates.length > rows.length;
    hasOlder = rows.length
      ? all.some(hand => Number(hand.hand_number) < Number(rows[0].hand_number))
      : all.some(hand => Number(hand.hand_number) <= after);
  } else {
    rows = all.slice(-limit);
    hasOlder = all.length > rows.length;
    hasNewer = false;
  }
  return { hands: clone(rows), has_older: hasOlder, has_newer: hasNewer };
}

export async function installMockBff(page: Page, input: MockBffOptions): Promise<MockBffController> {
  const options: MockBffOptions = { ...input, hands: [...input.hands] };
  const requests: { type: string; payload: Record<string, unknown> }[] = [];
  const gameId = String(options.game.game_id);
  let socketSend: ((message: Record<string, unknown>) => void) | null = null;
  let currentSocket: { close(options?: { code?: number; reason?: string }): Promise<void> } | null = null;
  let resolveSocket: ((send: (message: Record<string, unknown>) => void) => void) | null = null;
  const socketReady = new Promise<(message: Record<string, unknown>) => void>(resolve => { resolveSocket = resolve; });
  let failListTimes = options.failListTimes ?? 0;

  await page.routeWebSocket(url => url.pathname === "/ws", ws => {
    currentSocket = ws;
    socketSend = message => ws.send(JSON.stringify(message));
    resolveSocket?.(socketSend);
    ws.onMessage(raw => {
      const message = JSON.parse(String(raw)) as { protocol_version?: number; request_id?: string; type?: string; payload?: Record<string, unknown> };
      const type = message.type ?? "";
      const payload = message.payload ?? {};
      const requestId = message.request_id ?? "";
      requests.push({ type, payload });
      const respond = (body: unknown) => ws.send(JSON.stringify({ protocol_version: 1, type: "response", request_id: requestId, body }));
      const fail = (code: string, text: string) => ws.send(JSON.stringify({ protocol_version: 1, type: "error", request_id: requestId, error: { code, message: text } }));
      const partial = options.partial ?? (options.game.status === "running" || options.game.status === "queued");
      if (type === "bots.list") {
        respond({ bots: clone(options.bots) });
      } else if (type === "bots.get") {
        const botId = typeof payload.bot_id === "string" ? payload.bot_id : "";
        const detail = options.botDetails?.[botId];
        if (!detail) fail("unknown_bot", `Bot '${botId}' is not registered.`);
        else respond(clone(detail));
      } else if (type === "games.subscribe") {
        const snapshot: Record<string, unknown> = { game: clone(options.game), participants: clone(options.participants), partial };
        if (payload.include_hands !== false) snapshot.hands = [];
        respond({ snapshot });
      } else if (type === "games.get") {
        const body: Record<string, unknown> = { game: clone(options.game), participants: clone(options.participants), partial };
        if (payload.include_hands !== false) body.hands = [];
        respond(body);
      } else if (type === "games.unsubscribe") {
        respond({ unsubscribed: true });
      } else if (type === "play.subscribe") {
        if (!options.playState) fail("not_found", "Play session not found.");
        else respond({ state: clone(options.playState) });
      } else if (type === "play.act" || type === "play.continue" || type === "play.leave") {
        respond({ accepted: true });
      } else if (type === "play.unsubscribe") {
        respond({ unsubscribed: true });
      } else if (type === "hands.list") {
        if (failListTimes > 0) {
          failListTimes -= 1;
          fail("storage_error", "Could not list hands.");
        } else {
          respond(listHands(options, payload));
        }
      } else if (type === "hands.get") {
        const handNumber = Number(payload.hand_number);
        const hand = options.hands.find(item => Number(item.summary.hand_number) === handNumber);
        if (!hand) fail("not_found", "Hand not found.");
        else respond({ hand: clone(hand.detail) });
      } else {
        fail("unknown_command", "Unsupported command type.");
      }
    });
  });

  const emit = async (message: Record<string, unknown>) => {
    const send = socketSend ?? await socketReady;
    send(message);
  };

  return {
    requests,
    options,
    addHand(hand) {
      const existing = options.hands.findIndex(item => Number(item.summary.hand_number) === Number(hand.summary.hand_number));
      if (existing >= 0) options.hands[existing] = hand;
      else options.hands.push(hand);
      options.game.completed_hands = Math.max(Number(options.game.completed_hands ?? 0), Number(hand.summary.hand_number));
    },
    async emitHandCompleted(hand) {
      this.addHand(hand);
      await emit(handCompletedEvent(gameId, hand));
    },
    emit,
    setPlayState(state) {
      options.playState = state;
    },
    async closeSocket() {
      await currentSocket?.close({ code: 1011, reason: "test reconnect" });
    },
  };
}

export function mockGame(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    game_id: "1",
    match_id: "1",
    status: "completed",
    variant: "texas_holdem",
    requested_hands: 10,
    completed_hands: 10,
    small_blind: "1",
    big_blind: "2",
    initial_stack: "100",
    seed: "42",
    stop_reason: "requested_hands_complete",
    created_at: 1000,
    finished_at: 2000,
    failure: null,
    ...overrides,
  };
}

export function mockParticipants() {
  return [
    { player_id: "101", name: "Calling Station A", seat: 0, starting_stack: "100", final_stack: "100", chip_delta: "0" },
    { player_id: "102", name: "Calling Station B", seat: 1, starting_stack: "100", final_stack: "100", chip_delta: "0" },
  ];
}

export function mockBots() {
  return [
    { id: "calling-station-a", name: "Calling Station A", player_id: "101", bot_type: "type-calling", description: "Checks or calls with every hand." },
    { id: "calling-station-b", name: "Calling Station B", player_id: "102", bot_type: "type-calling", description: "Checks or calls with every hand." },
  ];
}
