export const UNLIMITED_HANDS = 4_294_967_295;
export type Envelope = { protocol_version: 1; type: string; request_id?: string; [key: string]: unknown };
export type GameWinner = { player_id: string; name: string };
export type GameRow = { game_id: string; match_id: string | null; status: string; requested_hands: number; completed_hands: number; small_blind: string; big_blind: string; created_at: number; finished_at: number | null; stop_reason: string | null; winners: GameWinner[] };
export type MatchPlayer = { player_id: string; name: string };
export type MatchRow = { match_id: string; status: string; requested_games: number; created_at: number; finished_at: number | null; games: GameRow[]; players?: MatchPlayer[] };
export type Bot = { id: string; name: string; player_id: string; bot_type: string; description?: string };
export type BotStats = { games: number; wins: number };
export type BotRecentMatch = { match_id: string; status: string; requested_games: number; created_at: number; finished_at: number | null; games: number; wins: number };
export type BotDetail = { bot: Bot; stats: BotStats; recent_matches: BotRecentMatch[] };
export type Participant = { player_id: string; name: string; seat: number; starting_stack: string; final_stack: string | null; chip_delta: string | null; is_human?: boolean };
export type HandEvent = { type: string; player_id?: string; action?: string; total?: string | null; paid?: string; amount?: string; big?: boolean; street?: string; cards?: string[]; winners?: string[]; button?: string; hand_id?: string; hole_cards?: string[] };
export type HandAward = { amount: string; winners: string[] };
export type HandStack = { player_id: string; seat: number; stack: string };
export type HandHoleCards = { player_id: string; cards: string[] };
export type Hand = { hand_number: number; hand_id: string; uuid: string; button_player_id: string; events: HandEvent[]; awards: HandAward[]; stacks: { player_id: string; stack: string }[] };
export type HandSummary = { hand_number: number; hand_id: string; uuid: string; button_player_id: string; board: string[]; awards: HandAward[]; pot: string; final_stacks?: HandStack[] };
export type HandDetail = { hand_number: number; hand_id: string; uuid: string; button_player_id: string; small_blind: string; big_blind: string; starting_stacks: HandStack[]; board: string[]; events: HandEvent[]; awards: HandAward[]; final_stacks: HandStack[]; hole_cards?: HandHoleCards[] };
export type HandsPage = { hands: HandSummary[]; has_older: boolean; has_newer: boolean };
export type Game = { game_id: string; match_id: string | null; status: string; variant: string; requested_hands: number; completed_hands: number; small_blind: string; big_blind: string; initial_stack: string; seed: string; stop_reason: string | null; created_at: number; finished_at: number | null; failure: string | null };
export type GameSnapshot = { game: Game; participants: Participant[]; hands?: Hand[]; partial: boolean };
type Pending = { resolve: (value: Envelope) => void; reject: (reason: Error) => void; timer: number };

export class AdminSocket {
  private socket!: WebSocket;
  private pending = new Map<string, Pending>();
  private listeners = new Set<(message: Envelope) => void>();
  private opened: Promise<void>;
  private closed = false;
  private hasConnected = false;
  private reconnectTimer = 0;
  private readonly url: string;
  constructor() {
    const configured = import.meta.env.VITE_ADMIN_WS as string | undefined;
    this.url = configured ?? `${location.protocol === "https:" ? "wss:" : "ws:"}//${location.hostname}:8080/ws`;
    this.opened = this.connect();
    this.opened.catch(() => undefined);
  }
  private connect() {
    const socket = new WebSocket(this.url);
    this.socket = socket;
    let hasOpened = false;
    const opened = new Promise<void>((resolve, reject) => {
      socket.addEventListener("open", () => { const reconnected = this.hasConnected; hasOpened = true; this.hasConnected = true; resolve(); if (reconnected) this.listeners.forEach(listener => listener({ protocol_version: 1, type: "connection.reconnected" })); }, { once: true });
      socket.addEventListener("error", () => { if (!hasOpened) reject(new Error("Could not connect to the Admin BFF at "+this.url)); });
    });
    socket.addEventListener("message", (event: MessageEvent<string>) => {
      let message: Envelope;
      try { message = JSON.parse(event.data) as Envelope; } catch { return; }
      const requestId = typeof message.request_id === "string" ? message.request_id : undefined;
      const pending = requestId ? this.pending.get(requestId) : undefined;
      if (pending && (message.type === "response" || message.type === "error")) {
        window.clearTimeout(pending.timer); this.pending.delete(requestId!);
        if (message.type === "error") {
          const error = message.error as { message?: string; code?: string } | undefined;
          pending.reject(new Error(error?.message ?? error?.code ?? "Request failed"));
        } else pending.resolve(message);
      } else this.listeners.forEach(listener => listener(message));
    });
    socket.addEventListener("close", () => {
      this.listeners.forEach(listener => listener({ protocol_version: 1, type: "connection.lost" }));
      this.pending.forEach(item => { window.clearTimeout(item.timer); item.reject(new Error("Connection to Admin BFF was closed")); });
      this.pending.clear();
      if (!this.closed) {
        this.opened = new Promise<void>((resolve, reject) => {
          this.reconnectTimer = window.setTimeout(() => { const next = this.connect(); this.opened = next; next.then(resolve, reject); }, 1000);
        });
        this.opened.catch(() => undefined);
      }
    });
    return opened;
  }
  onEvent(listener: (message: Envelope) => void) { this.listeners.add(listener); return () => this.listeners.delete(listener); }
  async request<T>(type: string, payload: Record<string, unknown> = {}): Promise<T> {
    await this.opened;
    const request_id = crypto.randomUUID();
    return new Promise<T>((resolve, reject) => {
      const timer = window.setTimeout(() => { this.pending.delete(request_id); reject(new Error("Request timed out")); }, 12_000);
      this.pending.set(request_id, { resolve: envelope => resolve(envelope.body as T), reject, timer });
      try { this.socket.send(JSON.stringify({ protocol_version: 1, request_id, type, payload })); }
      catch { window.clearTimeout(timer); this.pending.delete(request_id); reject(new Error("Connection to Admin BFF was lost")); }
    });
  }
  close() { this.closed = true; window.clearTimeout(this.reconnectTimer); this.socket.close(); }
}

export type PlayLegalActions = { to_call: string; can_fold: boolean; can_check: boolean; can_call: boolean; min_raise_to: string | null; max_raise_to: string | null };
export type PlayPlayer = { player_id: string; name: string; seat: number; stack: string; street_contribution: string; total_contribution: string; folded: boolean; all_in: boolean; is_human: boolean };
export type PlayAction = { street: string; player_id: string; kind: string; total: string };
export type PlayHandResult = { hand_number: string; hand_id: string; uuid: string; awards: HandAward[]; winners: string[]; board: string[]; hole_cards: HandHoleCards[]; final_stacks: HandStack[] };
export type PlayTurn = { request_id: string; legal_actions: PlayLegalActions };
export type PlayState = {
  game_id: string;
  match_id: string;
  status: string;
  human_player_id: string;
  hand_number: string;
  hand_id: string;
  button_player_id: string;
  actor_player_id?: string | null;
  small_blind: string;
  big_blind: string;
  street: string;
  board: string[];
  pot: string;
  players: PlayPlayer[];
  starting_stacks: HandStack[];
  actions: PlayAction[];
  hero: { player_id: string; hole_cards: string[] };
  turn: PlayTurn | null;
  result: PlayHandResult | null;
  pending_next_hand: boolean;
  failure?: string;
};
export type PlayCreateResponse = { accepted: true; game_id: string; match_id: string; play_id: string; player_id: string; token: string };

export type TournamentEntrant = { player_id: string; bot_id: string; name: string };
export type TournamentStanding = TournamentEntrant & { played: number; wins: number; losses: number; draws: number; byes: number; points: number; buchholz: number; net_chips: string };
export type TournamentPairingPlayer = { player_id: string; bot_id?: string | null; name: string };
export type TournamentPairing = {
  round: number;
  board: number;
  player_a: TournamentPairingPlayer;
  player_b: TournamentPairingPlayer | null;
  bye: boolean;
  match_id: string | null;
  game_id: string | null;
  status: string;
  winner_ids: string[];
  result: string;
};
export type TournamentSummary = {
  tournament_id: string;
  status: string;
  format: string;
  mode: string;
  rounds: number;
  completed_rounds: number;
  hands: number;
  initial_stack: string;
  small_blind: string;
  big_blind: string;
  created_at: number;
  finished_at: number | null;
  failure: string | null;
  entrant_count: number;
  entrants: TournamentEntrant[];
  standings: TournamentStanding[];
  games_total: number;
  games_completed: number;
  games_running: number;
};
export type TournamentDetail = TournamentSummary & { pairings: TournamentPairing[] };
