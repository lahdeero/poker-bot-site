import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useLocation, useNavigate, useParams } from "react-router-dom";
import { UNLIMITED_HANDS, type Bot, type Envelope, type Game, type GameSnapshot, type HandAward, type HandDetail, type HandEvent, type HandSummary, type HandsPage, type Participant } from "../api";
import { buildHandTimeline, clampFrameIndex, currentStreetLabel, formatBigBlinds, nextStreetFrameIndex, parseChips, previousStreetFrameIndex, sortHandSummaries, tableModelFromTimeline, type HandSortMode } from "../hand/timeline";
import { BotAvatar } from "../components/BotAvatar";
import { ErrorBox, Shell, Status, time } from "../components/Layout";
import { PokerTable } from "../components/PokerTable";
import { useAdminSocket } from "../hooks/useAdminSocket";
import { HandRail } from "./HandRail";
import { ReplayControls } from "./ReplayControls";

function mergeSummaries(...lists: HandSummary[][]): HandSummary[] {
  const byNumber = new Map<number, HandSummary>();
  for (const list of lists) for (const summary of list) byNumber.set(summary.hand_number, summary);
  return [...byNumber.values()].sort((left, right) => left.hand_number - right.hand_number);
}

function numberValue(value: unknown): number | null {
  if (typeof value === "number" && Number.isFinite(value)) return Math.trunc(value);
  if (typeof value === "string" && /^\d+$/.test(value)) return Number(value);
  return null;
}

function summaryFromLiveEvent(event: Envelope): HandSummary | null {
  const handNumber = numberValue(event["hand_number"]);
  if (handNumber === null) return null;
  const handId = typeof event["hand_id"] === "string" ? event["hand_id"] : String(handNumber);
  const handUuid = typeof event["uuid"] === "string" && event["uuid"] ? event["uuid"] : handId;
  const buttonPlayerId = typeof event["button_player_id"] === "string" ? event["button_player_id"] : "";
  const events = Array.isArray(event["events"]) ? (event["events"] as HandEvent[]) : [];
  let board: string[] = [];
  for (let index = events.length - 1; index >= 0; index -= 1) {
    const item = events[index];
    if (item.type === "board_dealt" && Array.isArray(item.cards)) {
      board = item.cards.filter((card): card is string => typeof card === "string").slice(0, 5);
      break;
    }
  }
  const rawAwards = Array.isArray(event["awards"]) ? event["awards"] : [];
  const awards: HandAward[] = [];
  for (const rawAward of rawAwards) {
    if (!rawAward || typeof rawAward !== "object") continue;
    const award = rawAward as Record<string, unknown>;
    const amount = typeof award.amount === "string" ? award.amount : typeof award.amount === "number" ? String(award.amount) : null;
    if (!amount) continue;
    const winners = Array.isArray(award.winners) ? award.winners.filter((winner): winner is string => typeof winner === "string") : [];
    awards.push({ amount, winners });
  }
  const pot = awards.reduce((sum, award) => sum + parseChips(award.amount), 0n).toString();
  return { hand_number: handNumber, hand_id: handId, uuid: handUuid, button_player_id: buttonPlayerId, board, awards, pot };
}

function emptyStateFor(game: Game) {
  const partial = game.status === "running" || game.status === "queued";
  if (partial) {
    return <div className="empty compact"><span className="empty-icon">♠</span><h2>Waiting for the first hand</h2><p>The game is active. Completed hands will appear here as they finish.</p></div>;
  }
  if (game.completed_hands > 0) {
    return <div className="empty compact"><span className="empty-icon">♠</span><h2>Legacy hand records unavailable</h2><p>Public hand records are unavailable for this legacy game.</p></div>;
  }
  if (game.status === "failed") {
    return <div className="empty compact"><span className="empty-icon">♠</span><h2>No completed hands</h2><p>This game failed before any public hand records were completed.</p></div>;
  }
  return <div className="empty compact"><span className="empty-icon">♠</span><h2>No hands played</h2><p>There are no public hand summaries for this game.</p></div>;
}

export function GameViewerPage() {
  const { gameId } = useParams();
  if (!gameId) return <Shell><ErrorBox message="Game not found."/><Link to="/matches" className="text-link">← Back to matches</Link></Shell>;
  return <GameViewer key={gameId} gameId={gameId} />;
}

function GameViewer({ gameId }: { gameId: string }) {
  const navigate = useNavigate();
  const location = useLocation();
  const initialSearchRef = useRef(location.search);
  const { socket, connectionLost } = useAdminSocket();

  const [game, setGame] = useState<Game | null>(null);
  const [participants, setParticipants] = useState<Participant[]>([]);
  const [shellLoading, setShellLoading] = useState(true);
  const [shellError, setShellError] = useState("");
  const [bots, setBots] = useState<Record<string, Bot>>({});

  const [summaries, setSummaries] = useState<HandSummary[]>([]);
  const [listLoaded, setListLoaded] = useState(false);
  const [listError, setListError] = useState("");
  const [hasOlder, setHasOlder] = useState(false);
  const [hasNewer, setHasNewer] = useState(false);
  const [selectedHandNumber, setSelectedHandNumber] = useState<number | null>(null);
  const [frameIndex, setFrameIndex] = useState(0);
  const [detailState, setDetailState] = useState<{ handNumber: number; hand: HandDetail } | null>(null);
  const [detailError, setDetailError] = useState("");
  const [pageLoading, setPageLoading] = useState<"older" | "newer" | null>(null);
  const [retryToken, setRetryToken] = useState(0);
  const [handSort, setHandSort] = useState<HandSortMode>("pot");

  const selectedRef = useRef<number | null>(null);
  const stepRef = useRef(0);
  const summariesRef = useRef<HandSummary[]>([]);
  const hasOlderRef = useRef(false);
  const hasNewerRef = useRef(false);
  const detailCacheRef = useRef(new Map<number, HandDetail>());
  const detailInFlightRef = useRef(new Map<number, Promise<HandDetail>>());
  const pageLoadingRef = useRef<"older" | "newer" | null>(null);
  const railRef = useRef<HTMLElement | null>(null);

  const updateSummaries = useCallback((next: HandSummary[]) => {
    summariesRef.current = next;
    setSummaries(next);
  }, []);
  const updateHasOlder = useCallback((value: boolean) => {
    hasOlderRef.current = value;
    setHasOlder(value);
  }, []);
  const updateHasNewer = useCallback((value: boolean) => {
    hasNewerRef.current = value;
    setHasNewer(value);
  }, []);

  const names = useMemo(() => {
    const map: Record<string, string> = {};
    for (const participant of participants) map[participant.player_id] = participant.name;
    for (const [playerId, bot] of Object.entries(bots)) map[playerId] = bot.name;
    return map;
  }, [participants, bots]);

  const activeDetail = detailState && detailState.handNumber === selectedHandNumber ? detailState.hand : null;
  const timeline = useMemo(() => (activeDetail ? buildHandTimeline(activeDetail, names) : null), [activeDetail, names]);
  const safeFrameIndex = timeline ? clampFrameIndex(timeline, frameIndex) : 0;
  const frame = timeline ? timeline.frames[safeFrameIndex] : null;
  const tableModel = useMemo(() => timeline && frame ? tableModelFromTimeline(timeline, frame, names) : null, [timeline, frame, names]);
  const selectedSummary = selectedHandNumber === null ? undefined : summaries.find(summary => summary.hand_number === selectedHandNumber);
  const heroPlayerId = useMemo(() => participants.find(participant => participant.is_human)?.player_id ?? null, [participants]);
  const partial = game ? game.status === "running" || game.status === "queued" : false;

  const loadDetail = useCallback(async (handNumber: number, force = false): Promise<HandDetail | null> => {
    if (!socket) return null;
    if (!force) {
      const cached = detailCacheRef.current.get(handNumber);
      if (cached) {
        if (selectedRef.current === handNumber) {
          setDetailState({ handNumber, hand: cached });
          setDetailError("");
        }
        return cached;
      }
    } else {
      detailCacheRef.current.delete(handNumber);
    }
    let request = detailInFlightRef.current.get(handNumber);
    if (!request) {
      request = socket.request<{ hand: HandDetail }>("hands.get", { game_id: gameId, hand_number: handNumber })
        .then(body => {
          detailCacheRef.current.set(handNumber, body.hand);
          detailInFlightRef.current.delete(handNumber);
          return body.hand;
        })
        .catch(error => {
          detailInFlightRef.current.delete(handNumber);
          throw error;
        });
      detailInFlightRef.current.set(handNumber, request);
    }
    if (selectedRef.current === handNumber) setDetailError("");
    try {
      const hand = await request;
      if (selectedRef.current === handNumber) {
        setDetailState({ handNumber, hand });
        setDetailError("");
      }
      return hand;
    } catch (error) {
      if (selectedRef.current === handNumber) setDetailError(error instanceof Error ? error.message : "Unable to load hand");
      return null;
    }
  }, [socket, gameId]);

  const selectHand = useCallback((handNumber: number, targetStep = 0) => {
    selectedRef.current = handNumber;
    stepRef.current = targetStep;
    setSelectedHandNumber(handNumber);
    setFrameIndex(targetStep);
    setDetailError("");
    const cached = detailCacheRef.current.get(handNumber);
    if (cached) setDetailState({ handNumber, hand: cached });
    else setDetailState(null);
    void loadDetail(handNumber);
  }, [loadDetail]);

  const goToFrame = useCallback((index: number) => {
    if (!timeline) return;
    const clamped = clampFrameIndex(timeline, index);
    stepRef.current = clamped;
    setFrameIndex(clamped);
  }, [timeline]);

  const loadOlderPage = useCallback(async (): Promise<HandSummary[]> => {
    if (!socket || pageLoadingRef.current) return [];
    const first = summariesRef.current[0];
    if (!first || !hasOlderRef.current) return [];
    pageLoadingRef.current = "older";
    setPageLoading("older");
    setListError("");
    try {
      const page = await socket.request<HandsPage>("hands.list", { game_id: gameId, limit: 50, before_hand_number: first.hand_number });
      updateSummaries(mergeSummaries(page.hands, summariesRef.current));
      updateHasOlder(page.has_older);
      return page.hands;
    } catch (error) {
      setListError(error instanceof Error ? error.message : "Unable to load older hands");
      return [];
    } finally {
      pageLoadingRef.current = null;
      setPageLoading(null);
    }
  }, [socket, gameId, updateSummaries, updateHasOlder, updateHasNewer]);

  const loadNewerPage = useCallback(async (): Promise<HandSummary[]> => {
    if (!socket || pageLoadingRef.current) return [];
    const list = summariesRef.current;
    const last = list[list.length - 1];
    if (!last || !hasNewerRef.current) return [];
    pageLoadingRef.current = "newer";
    setPageLoading("newer");
    setListError("");
    try {
      const page = await socket.request<HandsPage>("hands.list", { game_id: gameId, limit: 50, after_hand_number: last.hand_number });
      updateSummaries(mergeSummaries(list, page.hands));
      updateHasNewer(page.has_newer);
      return page.hands;
    } catch (error) {
      setListError(error instanceof Error ? error.message : "Unable to load newer hands");
      return [];
    } finally {
      pageLoadingRef.current = null;
      setPageLoading(null);
    }
  }, [socket, gameId, updateSummaries, updateHasOlder, updateHasNewer]);

  const moveHand = useCallback(async (direction: -1 | 1): Promise<boolean> => {
    const chronological = summariesRef.current;
    const list = handSort === "pot" ? sortHandSummaries(chronological, "pot") : chronological;
    if (!list.length) return false;
    const current = selectedRef.current;
    if (current === null) {
      selectHand(direction < 0 ? list[list.length - 1].hand_number : list[0].hand_number, 0);
      return true;
    }
    const index = list.findIndex(item => item.hand_number === current);
    if (index < 0) {
      selectHand(list[0].hand_number, 0);
      return true;
    }
    if (direction < 0) {
      if (index > 0) {
        selectHand(list[index - 1].hand_number, 0);
        return true;
      }
      if (handSort === "hand_number" && hasOlderRef.current) {
        const older = await loadOlderPage();
        if (older.length) {
          selectHand(older[older.length - 1].hand_number, 0);
          return true;
        }
      }
      return false;
    }
    if (index < list.length - 1) {
      selectHand(list[index + 1].hand_number, 0);
      return true;
    }
    if (handSort === "hand_number" && hasNewerRef.current) {
      const newer = await loadNewerPage();
      if (newer.length) {
        selectHand(newer[0].hand_number, 0);
        return true;
      }
    }
    return false;
  }, [selectHand, loadOlderPage, loadNewerPage, handSort]);

  const jumpToNewest = useCallback(async () => {
    if (!socket || pageLoadingRef.current) return;
    pageLoadingRef.current = "newer";
    setPageLoading("newer");
    setListError("");
    try {
      const page = await socket.request<HandsPage>("hands.list", { game_id: gameId, limit: 50 });
      updateSummaries(page.hands);
      updateHasOlder(page.has_older);
      updateHasNewer(false);
      const newest = page.hands[page.hands.length - 1];
      if (newest) selectHand(newest.hand_number, 0);
    } catch (error) {
      setListError(error instanceof Error ? error.message : "Unable to load the newest hands");
    } finally {
      pageLoadingRef.current = null;
      setPageLoading(null);
    }
  }, [socket, gameId, updateSummaries, updateHasOlder, updateHasNewer, selectHand]);

  const handleLiveHand = useCallback((event: Envelope) => {
    const summary = summaryFromLiveEvent(event);
    if (!summary) return;
    detailCacheRef.current.delete(summary.hand_number);
    detailInFlightRef.current.delete(summary.hand_number);
    const list = summariesRef.current;
    const existingIndex = list.findIndex(item => item.hand_number === summary.hand_number);
    if (existingIndex >= 0) {
      const next = [...list];
      next[existingIndex] = summary;
      updateSummaries(next);
    } else if (!list.length) {
      updateSummaries([summary]);
      updateHasOlder(false);
      updateHasNewer(false);
      if (selectedRef.current === null) selectHand(summary.hand_number, 0);
    } else {
      const last = list[list.length - 1].hand_number;
      if (summary.hand_number === last + 1) {
        updateSummaries(mergeSummaries(list, [summary]));
      } else if (summary.hand_number > last) {
        updateHasNewer(true);
      }
    }
    setGame(previous => previous ? { ...previous, completed_hands: Math.max(previous.completed_hands, summary.hand_number) } : previous);
  }, [selectHand, updateSummaries, updateHasOlder, updateHasNewer]);

  useEffect(() => {
    if (!socket || !gameId) return;
    let active = true;
    let refreshTimer = 0;

    setShellLoading(true);
    setShellError("");
    setListLoaded(false);
    setListError("");
    setDetailError("");
    setSummaries([]);
    summariesRef.current = [];
    setHasOlder(false);
    hasOlderRef.current = false;
    setHasNewer(false);
    hasNewerRef.current = false;
    selectedRef.current = null;
    setSelectedHandNumber(null);
    stepRef.current = 0;
    setFrameIndex(0);
    setDetailState(null);
    detailCacheRef.current.clear();
    detailInFlightRef.current.clear();
    pageLoadingRef.current = null;
    setPageLoading(null);

    const subscribe = async (): Promise<GameSnapshot | null> => {
      try {
        const body = await socket.request<{ snapshot: GameSnapshot }>("games.subscribe", { game_id: gameId, include_hands: false });
        if (!active) return null;
        setGame(body.snapshot.game);
        setParticipants(body.snapshot.participants);
        setShellError("");
        setShellLoading(false);
        return body.snapshot;
      } catch (error) {
        if (!active) return null;
        setShellError(error instanceof Error ? error.message : "Could not load game");
        setShellLoading(false);
        return null;
      }
    };

    const refreshShell = async () => {
      try {
        const body = await socket.request<{ game: Game; participants: Participant[] }>("games.get", { game_id: gameId, include_hands: false });
        if (!active) return;
        setGame(body.game);
        setParticipants(body.participants);
      } catch {
        // Keep the last known game shell visible.
      }
    };

    const loadBots = async () => {
      try {
        const body = await socket.request<{ bots: Bot[] }>("bots.list");
        if (active) setBots(Object.fromEntries(body.bots.map(bot => [bot.player_id, bot])));
      } catch {
        // Avatars still fall back deterministically when bot metadata is unavailable.
      }
    };

    const initialize = async () => {
      const params = new URLSearchParams(initialSearchRef.current);
      const rawHand = params.get("hand");
      const rawStep = params.get("step");
      const queryHand = rawHand && /^[1-9]\d*$/.test(rawHand) ? Number(rawHand) : null;
      const queryStep = rawStep && /^\d+$/.test(rawStep) ? Number(rawStep) : 0;
      try {
        let page: HandsPage | null = null;
        let chosen: number | null = null;
        if (queryHand !== null && Number.isSafeInteger(queryHand)) {
          page = await socket.request<HandsPage>("hands.list", { game_id: gameId, limit: 50, before_hand_number: queryHand + 1 });
          if (!active) return;
          if (page.hands.some(item => item.hand_number === queryHand)) chosen = queryHand;
        }
        if (chosen === null) {
          page = await socket.request<HandsPage>("hands.list", { game_id: gameId, limit: 50, after_hand_number: 0 });
          if (!active) return;
          chosen = page.hands.length ? page.hands[0].hand_number : null;
        }
        const resolved = page;
        if (!resolved) return;
        updateSummaries(resolved.hands);
        updateHasOlder(resolved.has_older);
        updateHasNewer(resolved.has_newer);
        setListLoaded(true);
        setListError("");
        if (chosen !== null) selectHand(chosen, chosen === queryHand ? queryStep : 0);
        else {
          selectedRef.current = null;
          setSelectedHandNumber(null);
          setDetailState(null);
          setDetailError("");
        }
      } catch (error) {
        if (!active) return;
        setListLoaded(true);
        setListError(error instanceof Error ? error.message : "Unable to load hands");
      }
    };

    const reconcile = async () => {
      const snapshot = await subscribe();
      if (!snapshot || !active) return;
      void loadBots();
      const current = selectedRef.current;
      if (current !== null) {
        try {
          const page = await socket.request<HandsPage>("hands.list", { game_id: gameId, limit: 50, before_hand_number: current + 1 });
          if (!active) return;
          if (page.hands.some(item => item.hand_number === current)) {
            updateSummaries(page.hands);
            updateHasOlder(page.has_older);
            updateHasNewer(page.has_newer);
          } else {
            const first = await socket.request<HandsPage>("hands.list", { game_id: gameId, limit: 50, after_hand_number: 0 });
            if (!active) return;
            updateSummaries(first.hands);
            updateHasOlder(first.has_older);
            updateHasNewer(first.has_newer);
            if (first.hands.length) selectHand(first.hands[0].hand_number, 0);
          }
        } catch (error) {
          if (active) setListError(error instanceof Error ? error.message : "Unable to refresh hands");
        }
        void loadDetail(current, true);
      } else {
        try {
          const page = await socket.request<HandsPage>("hands.list", { game_id: gameId, limit: 50, after_hand_number: 0 });
          if (!active) return;
          updateSummaries(page.hands);
          updateHasOlder(page.has_older);
          updateHasNewer(page.has_newer);
          setListLoaded(true);
          if (page.hands.length) selectHand(page.hands[0].hand_number, 0);
        } catch (error) {
          if (active) setListError(error instanceof Error ? error.message : "Unable to refresh hands");
        }
      }
    };

    const off = socket.onEvent((event: Envelope) => {
      if (event.type === "connection.reconnected") {
        void reconcile();
        return;
      }
      if (event.game_id !== gameId) return;
      if (event.type === "hand.completed") {
        handleLiveHand(event);
        return;
      }
      if (event.type === "game.updated") {
        setGame(previous => {
          if (!previous) return previous;
          return {
            ...previous,
            status: typeof event.status === "string" ? event.status : previous.status,
            completed_hands: typeof event.completed_hands === "number" ? event.completed_hands : previous.completed_hands,
            failure: typeof event.failure === "string" ? event.failure : previous.failure,
          };
        });
        window.clearTimeout(refreshTimer);
        refreshTimer = window.setTimeout(() => void refreshShell(), 250);
      }
    });

    void (async () => {
      void loadBots();
      const snapshot = await subscribe();
      if (!snapshot || !active) return;
      await initialize();
    })();

    return () => {
      active = false;
      off();
      window.clearTimeout(refreshTimer);
    };
  }, [socket, gameId, retryToken, handleLiveHand, updateSummaries, updateHasOlder, updateHasNewer, selectHand, loadDetail]);

  useEffect(() => {
    if (!timeline) return;
    const clamped = clampFrameIndex(timeline, stepRef.current);
    if (clamped !== stepRef.current) {
      stepRef.current = clamped;
      setFrameIndex(clamped);
    }
  }, [timeline]);

  useEffect(() => {
    if (selectedHandNumber === null) return;
    const params = new URLSearchParams(location.search);
    if (params.get("hand") === String(selectedHandNumber) && params.get("step") === String(frameIndex)) return;
    params.set("hand", String(selectedHandNumber));
    params.set("step", String(frameIndex));
    navigate(`${location.pathname}?${params.toString()}`, { replace: true });
  }, [selectedHandNumber, frameIndex, location.pathname, location.search, navigate]);

  useEffect(() => {
    if (!socket || selectedHandNumber === null) return;
    void loadDetail(selectedHandNumber);
    const index = summaries.findIndex(item => item.hand_number === selectedHandNumber);
    if (index > 0) void loadDetail(summaries[index - 1].hand_number);
    if (index >= 0 && index < summaries.length - 1) void loadDetail(summaries[index + 1].hand_number);
    if (hasNewer && index >= 0 && index >= summaries.length - 5) void loadNewerPage();
    if (hasOlder && index >= 0 && index <= 4) void loadOlderPage();
  }, [socket, selectedHandNumber, summaries, hasNewer, hasOlder, loadDetail, loadNewerPage, loadOlderPage]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.altKey || event.metaKey) return;
      const target = event.target as HTMLElement | null;
      if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.tagName === "SELECT" || target.isContentEditable)) return;
      let handled = false;
      const currentStep = timeline ? clampFrameIndex(timeline, frameIndex) : null;
      if (event.key === "ArrowLeft" && !event.shiftKey && timeline && currentStep !== null) {
        if (currentStep > 0) {
          goToFrame(currentStep - 1);
          handled = true;
        }
      } else if (event.key === "ArrowRight" && !event.shiftKey && timeline && currentStep !== null) {
        if (currentStep < timeline.frames.length - 1) {
          goToFrame(currentStep + 1);
          handled = true;
        }
      } else if (event.key === "ArrowLeft" && event.shiftKey && timeline && currentStep !== null) {
        const targetIndex = previousStreetFrameIndex(timeline, currentStep);
        if (targetIndex !== null && targetIndex !== currentStep) {
          goToFrame(targetIndex);
          handled = true;
        }
      } else if (event.key === "ArrowRight" && event.shiftKey && timeline && currentStep !== null) {
        const targetIndex = nextStreetFrameIndex(timeline, currentStep);
        if (targetIndex !== null && targetIndex !== currentStep) {
          goToFrame(targetIndex);
          handled = true;
        }
      } else if (event.key === "ArrowUp") {
        const list = handSort === "pot" ? sortHandSummaries(summariesRef.current, "pot") : summariesRef.current;
        if (list.length && selectedRef.current !== null) {
          const index = list.findIndex(item => item.hand_number === selectedRef.current);
          if (index > 0 || (index === 0 && handSort === "hand_number" && hasOlderRef.current)) {
            handled = true;
            void moveHand(-1);
          }
        }
      } else if (event.key === "ArrowDown") {
        const list = handSort === "pot" ? sortHandSummaries(summariesRef.current, "pot") : summariesRef.current;
        if (list.length && selectedRef.current !== null) {
          const index = list.findIndex(item => item.hand_number === selectedRef.current);
          if (index >= 0 && (index < list.length - 1 || (handSort === "hand_number" && hasNewerRef.current))) {
            handled = true;
            void moveHand(1);
          }
        } else if (list.length && selectedRef.current === null) {
          handled = true;
          selectHand(list[0].hand_number, 0);
        }
      } else if ((event.key === "Home" || event.key === "End") && railRef.current?.contains(document.activeElement)) {
        const list = handSort === "pot" ? sortHandSummaries(summariesRef.current, "pot") : summariesRef.current;
        if (list.length) {
          handled = true;
          selectHand(event.key === "Home" ? list[0].hand_number : list[list.length - 1].hand_number, 0);
        }
      }
      if (handled) event.preventDefault();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [timeline, frameIndex, goToFrame, moveHand, selectHand, handSort]);

  if (shellLoading) return <Shell><div className="loading page-loading"><span className="spinner"/>Loading game…</div></Shell>;
  if (shellError || !game) {
    return <Shell>
      <ErrorBox message={shellError || "Game not found"}/>
      <div className="error-actions">
        <button type="button" className="button secondary" onClick={() => setRetryToken(value => value + 1)}>Retry</button>
        <Link to="/matches" className="text-link">← Back to matches</Link>
      </div>
    </Shell>;
  }

  const nameOf = (id: string) => names[id] ?? `Player ${id}`;
  const announcement = selectedHandNumber === null
    ? "No hand selected"
    : timeline && frame
      ? `Hand ${selectedHandNumber}, step ${safeFrameIndex + 1} of ${timeline.frames.length}, ${currentStreetLabel(frame)}. ${frame.description || currentStreetLabel(frame)}`
      : `Hand ${selectedHandNumber} selected, loading hand`;
  const selectedButton = selectedSummary ? nameOf(selectedSummary.button_player_id) : null;

  return <Shell>
    <section className="detail-heading game-heading">
      <div className="game-heading-line">
        <div className="breadcrumb"><Link to="/matches">MATCHES</Link>{game.match_id && <><span>/</span><Link to={`/matches/${game.match_id}`}>MATCH #{game.match_id}</Link></>}</div>
        <h1>Game {game.game_id}</h1>
        <p>Created {time(game.created_at)} {game.finished_at ? `· Finished ${time(game.finished_at)}` : ""}</p>
      </div>
      <Status value={game.status}/>
    </section>
    {game.failure && <ErrorBox message={game.failure}/>}
    {connectionLost && <div className="notice" role="status">Connection lost. Reconnecting…</div>}
    <div className="metric-grid">
      <div className="metric"><span>HANDS PLAYED</span><strong>{game.completed_hands}<small>{game.requested_hands === UNLIMITED_HANDS ? " · open-ended" : ` / ${game.requested_hands}`}</small></strong></div>
      <div className="metric"><span>BLINDS</span><strong>{formatBigBlinds(game.small_blind, game.big_blind)} <small>/</small> {formatBigBlinds(game.big_blind, game.big_blind)}</strong></div>
      <div className="metric"><span>STARTING STACK</span><strong>{formatBigBlinds(game.initial_stack, game.big_blind)}</strong></div>
      <div className="metric"><span>SEED</span><strong className="mono">{game.seed}</strong></div>
    </div>
    {participants.length > 0 && <section className="participant-list compact-roster" aria-label="Players">
      {participants.map(player => (
        <div className="participant" key={player.player_id}>
          <BotAvatar playerId={player.player_id} name={player.name} bots={bots} size={28} />
          <span className="participant-name"><strong>{player.name}</strong><small>SEAT {String(player.seat + 1).padStart(2, "0")}</small></span>
          <span className="stack-cell" aria-label={`${player.final_stack === null ? "Stack" : "Final stack"} ${formatBigBlinds(player.final_stack ?? player.starting_stack, game.big_blind)}`}><small>{player.final_stack === null ? "STACK" : "FINAL"}</small><strong>{formatBigBlinds(player.final_stack ?? player.starting_stack, game.big_blind)}</strong></span>
          <span className={`delta ${player.chip_delta?.startsWith("-") ? "negative" : ""}`}>{player.chip_delta === null ? "—" : `${player.chip_delta.startsWith("-") || player.chip_delta === "0" ? "" : "+"}${formatBigBlinds(player.chip_delta, game.big_blind)}`}</span>
        </div>
      ))}
    </section>}
    {listError && <div className="list-error"><ErrorBox message={listError}/><button type="button" className="button secondary" onClick={() => setRetryToken(value => value + 1)}>Retry hands</button></div>}
    <div className="viewer-layout">
      <section className="viewer-stage" aria-label="Hand viewer">
        {selectedHandNumber !== null ? <>
          <div className="viewer-stage-header">
            <div>
              <div className="eyebrow">HAND {String(selectedHandNumber).padStart(3, "0")}</div>
              <h2>{selectedButton ? `Button: ${selectedButton}` : `Hand ${selectedHandNumber}`}</h2>
            </div>
            <span className="detail-hand-id" data-testid="hand-uuid" title="Hand UUID">UUID {activeDetail?.uuid ?? selectedSummary?.uuid ?? "—"}</span>
          </div>
          {activeDetail && timeline && frame && tableModel ? <>
            <PokerTable model={tableModel} bots={bots} heroPlayerId={heroPlayerId}/>
            <ReplayControls timeline={timeline} frame={frame} frameIndex={safeFrameIndex} onFrame={goToFrame} names={names} bots={bots}/>
          </> : detailError ? <div className="stage-error">
            <ErrorBox message={detailError}/>
            <button type="button" className="button secondary" onClick={() => void loadDetail(selectedHandNumber, true)}>Retry hand</button>
          </div> : <div className="loading"><span className="spinner"/>Loading hand…</div>}
        </> : listError ? (
          <div className="empty compact"><h2>Unable to load hands</h2><p>Use the retry action above to try again.</p></div>
        ) : listLoaded ? emptyStateFor(game) : (
          <div className="loading"><span className="spinner"/>Loading hands…</div>
        )}
      </section>
      <HandRail
        summaries={summaries}
        selectedHandNumber={selectedHandNumber}
        onSelect={handNumber => {
          if (handNumber === selectedRef.current) return;
          selectHand(handNumber, 0);
        }}
        names={names}
        bots={bots}
        bigBlind={game.big_blind}
        hasOlder={hasOlder}
        hasNewer={hasNewer}
        onLoadOlder={() => void loadOlderPage()}
        onLoadNewer={() => void loadNewerPage()}
        onJumpNewest={() => void jumpToNewest()}
        sort={handSort}
        onSortChange={setHandSort}
        loading={pageLoading}
        railRef={railRef}
      />
    </div>
    <div className="sr-only" aria-live="polite" aria-atomic="true">{announcement}</div>
    {partial && selectedHandNumber !== null && <div className="waiting-note" role="status">Game is in progress. Waiting for the next hand…</div>}
  </Shell>;
}
