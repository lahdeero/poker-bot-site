export type Envelope = { protocol_version: 1; type: string; request_id?: string; [key: string]: unknown };
export type GameWinner = { player_id: string; name: string };
export type GameRow = { game_id: string; match_id: string | null; status: string; requested_hands: number; completed_hands: number; created_at: number; finished_at: number | null; stop_reason: string | null; winners: GameWinner[] };
export type MatchRow = { match_id: string; status: string; requested_games: number; created_at: number; finished_at: number | null; games: GameRow[] };
export type Bot = { id: string; name: string; player_id: string; bot_type: string };
export type Participant = { player_id: string; name: string; seat: number; starting_stack: string; final_stack: string | null; chip_delta: string | null };
export type HandEvent = { type: string; player_id?: string; action?: string; total?: string | null; paid?: string; amount?: string; big?: boolean; street?: string; cards?: string[]; winners?: string[]; button?: string; };
export type Hand = { hand_number: number; hand_id: string; button_player_id: string; events: HandEvent[]; awards: { amount: string; winners: string[] }[]; stacks: { player_id: string; stack: string }[] };
export type Game = { game_id: string; match_id: string | null; status: string; variant: string; requested_hands: number; completed_hands: number; small_blind: string; big_blind: string; initial_stack: string; seed: string; stop_reason: string | null; created_at: number; finished_at: number | null; failure: string | null };
export type GameSnapshot = { game: Game; participants: Participant[]; hands: Hand[]; partial: boolean };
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
