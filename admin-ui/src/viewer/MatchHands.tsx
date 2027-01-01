import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useParams } from "react-router-dom";
import { type Bot, type HandSummary, type HandsPage, type MatchRow } from "../api";
import { HandSummaryRow } from "../components/HandSummaryRow";
import { ErrorBox, Shell } from "../components/Layout";
import { parseChips } from "../hand/timeline";
import { useAdminSocket } from "../hooks/useAdminSocket";

type LoadedHand = HandSummary & { game_id: string };
type GameHandState = {
  game_id: string;
  hands: HandSummary[];
  hasOlder: boolean;
  loaded: boolean;
  error: string;
  loadingOlder: boolean;
};
type SortMode = "pot" | "game_order";
const PAGE_SIZE = 50;
const CONCURRENCY = 6;

function mergeHands(existing: HandSummary[], incoming: HandSummary[]): HandSummary[] {
  const byNumber = new Map<number, HandSummary>();
  for (const hand of existing) byNumber.set(hand.hand_number, hand);
  for (const hand of incoming) byNumber.set(hand.hand_number, hand);
  return [...byNumber.values()].sort((left, right) => left.hand_number - right.hand_number);
}

async function runBatched<T>(items: T[], worker: (item: T) => Promise<void>): Promise<void> {
  let cursor = 0;
  const runners = Array.from({ length: Math.min(CONCURRENCY, items.length) }, async () => {
    while (cursor < items.length) {
      const item = items[cursor];
      cursor += 1;
      await worker(item);
    }
  });
  await Promise.all(runners);
}

export function MatchHandsPage() {
  const { matchId } = useParams();
  const { socket } = useAdminSocket();
  const [match, setMatch] = useState<MatchRow | null>(null);
  const [bots, setBots] = useState<Record<string, Bot>>({});
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [sort, setSort] = useState<SortMode>("pot");
  const [retryToken, setRetryToken] = useState(0);
  const [gameStates, setGameStates] = useState<Record<string, GameHandState>>({});
  const gameStatesRef = useRef<Record<string, GameHandState>>({});
  const loadingOlderRef = useRef(false);
  const [loadingOlder, setLoadingOlder] = useState(false);

  const updateGameStates = useCallback((next: Record<string, GameHandState>) => {
    gameStatesRef.current = next;
    setGameStates(next);
  }, []);

  useEffect(() => {
    if (!socket || !matchId) return;
    let active = true;
    setLoading(true);
    setError("");
    setMatch(null);
    updateGameStates({});
    loadingOlderRef.current = false;
    setLoadingOlder(false);
    void socket.request<{ bots: Bot[] }>("bots.list")
      .then(body => { if (active) setBots(Object.fromEntries(body.bots.map(bot => [bot.player_id, bot]))); })
      .catch(() => undefined);
    const load = async () => {
      try {
        const body = await socket.request<{ match: MatchRow }>("matches.get", { match_id: matchId });
        if (!active) return;
        setMatch(body.match);
        const games = body.match.games.filter(game => game.completed_hands > 0);
        const initial: Record<string, GameHandState> = {};
        for (const game of games) {
          initial[game.game_id] = { game_id: game.game_id, hands: [], hasOlder: false, loaded: false, error: "", loadingOlder: false };
        }
        updateGameStates(initial);
        await runBatched(games, async game => {
          try {
            const page = await socket.request<HandsPage>("hands.list", { game_id: game.game_id, limit: PAGE_SIZE });
            if (!active) return;
            const current = gameStatesRef.current;
            const entry = current[game.game_id] ?? initial[game.game_id];
            updateGameStates({
              ...current,
              [game.game_id]: { ...entry, hands: mergeHands(entry.hands, page.hands), hasOlder: page.has_older, loaded: true, error: "" },
            });
          } catch (caught) {
            if (!active) return;
            const current = gameStatesRef.current;
            const entry = current[game.game_id] ?? initial[game.game_id];
            updateGameStates({
              ...current,
              [game.game_id]: { ...entry, loaded: true, error: caught instanceof Error ? caught.message : "Unable to load hands" },
            });
          }
        });
      } catch (caught) {
        if (active) setError(caught instanceof Error ? caught.message : "Unable to load match");
      } finally {
        if (active) setLoading(false);
      }
    };
    void load();
    return () => {
      active = false;
    };
  }, [socket, matchId, retryToken, updateGameStates]);

  const names = useMemo(() => {
    const map: Record<string, string> = {};
    for (const player of match?.players ?? []) map[player.player_id] = player.name;
    for (const [playerId, bot] of Object.entries(bots)) map[playerId] = bot.name;
    return map;
  }, [match, bots]);

  const gameOrder = useMemo(() => {
    const order = new Map<string, number>();
    for (const [index, game] of (match?.games ?? []).entries()) order.set(game.game_id, index);
    return order;
  }, [match]);

  const bigBlinds = useMemo(() => new Map((match?.games ?? []).map(game => [game.game_id, game.big_blind])), [match]);

  const loadedHands = useMemo<LoadedHand[]>(() => {
    const hands: LoadedHand[] = [];
    for (const state of Object.values(gameStates)) {
      for (const hand of state.hands) hands.push({ ...hand, game_id: state.game_id });
    }
    return hands.sort((left, right) => {
      if (sort === "pot") {
        const leftPot = parseChips(left.pot);
        const rightPot = parseChips(right.pot);
        if (leftPot !== rightPot) return leftPot > rightPot ? -1 : 1;
      }
      const gameDifference = (gameOrder.get(left.game_id) ?? Number.MAX_SAFE_INTEGER) - (gameOrder.get(right.game_id) ?? Number.MAX_SAFE_INTEGER);
      if (gameDifference !== 0) return gameDifference;
      return left.hand_number - right.hand_number;
    });
  }, [gameStates, sort, gameOrder]);

  const states = Object.values(gameStates);
  const anyOlder = states.some(state => state.hasOlder);
  const loadingInitial = loading || (states.length > 0 && states.some(state => !state.loaded));
  const errors = states.filter(state => state.error).map(state => state.error);
  const gamesWithHands = match?.games.filter(game => game.completed_hands > 0).length ?? 0;

  const loadOlder = useCallback(async () => {
    if (!socket || loadingOlderRef.current) return;
    const pending = Object.values(gameStatesRef.current).filter(state => state.hasOlder && !state.loadingOlder);
    if (!pending.length) return;
    loadingOlderRef.current = true;
    setLoadingOlder(true);
    updateGameStates(Object.fromEntries(Object.entries(gameStatesRef.current).map(([id, state]) => [
      id,
      { ...state, loadingOlder: state.hasOlder && !state.loadingOlder },
    ])));
    await runBatched(pending, async state => {
      const oldest = state.hands[0]?.hand_number;
      if (oldest === undefined) return;
      try {
        const page = await socket.request<HandsPage>("hands.list", { game_id: state.game_id, limit: PAGE_SIZE, before_hand_number: oldest });
        const current = gameStatesRef.current;
        const entry = current[state.game_id] ?? state;
        updateGameStates({
          ...current,
          [state.game_id]: {
            ...entry,
            hands: mergeHands(entry.hands, page.hands),
            hasOlder: page.has_older,
            error: "",
            loadingOlder: false,
          },
        });
      } catch (caught) {
        const current = gameStatesRef.current;
        const entry = current[state.game_id] ?? state;
        updateGameStates({
          ...current,
          [state.game_id]: { ...entry, loadingOlder: false, error: caught instanceof Error ? caught.message : "Unable to load older hands" },
        });
      }
    });
    loadingOlderRef.current = false;
    setLoadingOlder(false);
    updateGameStates(Object.fromEntries(Object.entries(gameStatesRef.current).map(([id, state]) => [id, { ...state, loadingOlder: false }])));
  }, [socket, updateGameStates]);

  if (loading) return <Shell><div className="loading page-loading"><span className="spinner"/>Loading match hands…</div></Shell>;
  if (error || !match) {
    return <Shell>
      <ErrorBox message={error || "Match not found"}/>
      <div className="error-actions">
        <button type="button" className="button secondary" onClick={() => setRetryToken(value => value + 1)}>Retry</button>
        <Link to="/matches" className="text-link">← Back to matches</Link>
      </div>
    </Shell>;
  }

  return <Shell>
    <div className="breadcrumb">
      <Link to="/matches">MATCHES</Link><span>/</span>
      <Link to={`/matches/${match.match_id}`}>MATCH #{match.match_id}</Link><span>/</span>
      <span>HANDS</span>
    </div>
    <section className="detail-heading">
      <div>
        <div className="eyebrow">CONTROL ROOM / MATCH #{match.match_id}</div>
        <h1>Match hands</h1>
        <p>Browse hands played across {match.games.length} {match.games.length === 1 ? "game" : "games"}.</p>
      </div>
      <div className="detail-heading-actions">
        <Link className="button secondary" to={`/matches/${match.match_id}`}>← Match summary</Link>
      </div>
    </section>
    {errors.length > 0 && <ErrorBox message={errors[0]}/>}
    <section className="history-section">
      <div className="section-heading">
        <div>
          <div className="eyebrow">HAND RECORDS</div>
          <h2>Hands</h2>
        </div>
        <div className="match-hands-controls">
          <span className="quiet">{loadedHands.length} loaded{anyOlder ? "+" : ""} from {gamesWithHands} {gamesWithHands === 1 ? "game" : "games"}</span>
          <div className="rail-sort" role="group" aria-label="Sort hands">
            <button type="button" className={sort === "pot" ? "active" : ""} aria-pressed={sort === "pot"} onClick={() => setSort("pot")}>Pot size</button>
            <button type="button" className={sort === "game_order" ? "active" : ""} aria-pressed={sort === "game_order"} onClick={() => setSort("game_order")}>Game order</button>
          </div>
        </div>
      </div>
      {loadingInitial ? (
        <div className="loading"><span className="spinner"/>Loading hands…</div>
      ) : loadedHands.length ? (
        <div className="match-hands-list" aria-label="Match hands">
          {loadedHands.map(hand => (
            <HandSummaryRow
              key={`${hand.game_id}-${hand.hand_number}`}
              summary={hand}
              names={names}
              bots={bots}
              bigBlind={bigBlinds.get(hand.game_id) ?? "2"}
              gameId={hand.game_id}
              href={`/games/${hand.game_id}?hand=${hand.hand_number}&step=0`}
              className="match-hand-row"
            />
          ))}
        </div>
      ) : (
        <div className="empty compact"><h3>No hands played yet</h3><p>Hands will appear here as games in this match complete them.</p></div>
      )}
      {anyOlder && (
        <div className="match-hands-more">
          <button type="button" className="button secondary" onClick={() => void loadOlder()} disabled={loadingOlder}>
            {loadingOlder ? "Loading older hands…" : "Load older hands"}
          </button>
        </div>
      )}
    </section>
  </Shell>;
}
