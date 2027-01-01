import { useEffect, useMemo, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import type { Bot, Envelope, HandSummary, HandsPage, PlayState } from "../api";
import { STREET_LABELS } from "../components/ActionTrail";
import { ErrorBox, Shell, Status } from "../components/Layout";
import { PokerTable } from "../components/PokerTable";
import { formatBigBlinds, parseChips, sortHandSummaries } from "../hand/timeline";
import { useAdminSocket } from "../hooks/useAdminSocket";
import { buildLiveTableModel } from "./liveFrame";
import { PlayControls } from "./PlayControls";
import { PlayHistory } from "./PlayHistory";
import { loadPlayToken } from "./session";

function mergeSummaries(...lists: HandSummary[][]): HandSummary[] {
  const byNumber = new Map<number, HandSummary>();
  for (const list of lists) for (const summary of list) byNumber.set(summary.hand_number, summary);
  return [...byNumber.values()].sort((left, right) => left.hand_number - right.hand_number);
}

function summaryFromResult(play: PlayState): HandSummary | null {
  const result = play.result;
  if (!result) return null;
  const handNumber = Number(result.hand_number || play.hand_number);
  if (!Number.isFinite(handNumber)) return null;
  return {
    hand_number: handNumber,
    hand_id: result.hand_id,
    uuid: result.uuid || result.hand_id,
    button_player_id: play.button_player_id,
    board: result.board ?? [],
    awards: result.awards ?? [],
    pot: result.awards.reduce((sum, award) => sum + parseChips(award.amount), 0n).toString(),
    final_stacks: result.final_stacks ?? [],
  };
}

export function PlayPage() {
  const { gameId } = useParams();
  if (!gameId) return <Shell><ErrorBox message="Play session not found."/><Link to="/play" className="button primary">Play with bots</Link></Shell>;
  return <PlaySessionPage key={gameId} gameId={gameId}/>;
}

function PlaySessionPage({ gameId }: { gameId: string }) {
  const navigate = useNavigate();
  const token = useMemo(() => loadPlayToken(gameId), [gameId]);
  const { socket, connectionLost } = useAdminSocket();
  const [play, setPlay] = useState<PlayState | null>(null);
  const [loading, setLoading] = useState(Boolean(token));
  const [error, setError] = useState("");
  const [retryToken, setRetryToken] = useState(0);
  const [bots, setBots] = useState<Record<string, Bot>>({});
  const [summaries, setSummaries] = useState<HandSummary[]>([]);
  const [viewMode, setViewMode] = useState<"live" | "history">("live");
  const [historyHandNumber, setHistoryHandNumber] = useState<number | null>(null);
  const [leaving, setLeaving] = useState(false);
  const [leaveError, setLeaveError] = useState("");

  useEffect(() => {
    if (!socket) return;
    let active = true;
    void socket.request<{ bots: Bot[] }>("bots.list")
      .then(body => { if (active) setBots(Object.fromEntries(body.bots.map(bot => [bot.player_id, bot]))); })
      .catch(() => undefined);
    return () => { active = false; };
  }, [socket]);

  useEffect(() => {
    if (!socket || !token) return;
    let active = true;
    let subscribed = false;
    let receivedUpdate = false;
    setLoading(true);
    setError("");
    const subscribe = async () => {
      try {
        const body = await socket.request<{ state: PlayState }>("play.subscribe", { game_id: gameId, token });
        if (!active) return;
        subscribed = true;
        if (!receivedUpdate) setPlay(body.state);
        setError("");
        setLoading(false);
      } catch (caught) {
        if (!active) return;
        setLoading(false);
        setError(caught instanceof Error ? caught.message : "Unable to join play session");
      }
    };
    const off = socket.onEvent((event: Envelope) => {
      if (event.type === "connection.reconnected") {
        receivedUpdate = false;
        void subscribe();
        return;
      }
      if (event.type !== "play.updated" || event.game_id !== gameId) return;
      const state = event.state as PlayState | undefined;
      if (!state) return;
      receivedUpdate = true;
      setPlay(state);
      setLoading(false);
      setError("");
    });
    void subscribe();
    return () => {
      active = false;
      off();
      if (subscribed) void socket.request("play.unsubscribe", { game_id: gameId }).catch(() => undefined);
    };
  }, [socket, token, gameId, retryToken]);

  useEffect(() => {
    if (!socket || !play) return;
    const summary = summaryFromResult(play);
    if (summary) setSummaries(previous => mergeSummaries(previous, [summary]));
  }, [socket, play]);

  useEffect(() => {
    if (!socket || !play) return;
    let active = true;
    void socket.request<HandsPage>("hands.list", { game_id: gameId, limit: 50 })
      .then(body => {
        if (active) setSummaries(previous => mergeSummaries(previous, body.hands));
      })
      .catch(() => undefined);
    return () => { active = false; };
  }, [socket, gameId, play?.result?.hand_number, play?.status]);

  const names = useMemo(() => {
    const map: Record<string, string> = {};
    for (const player of play?.players ?? []) map[player.player_id] = player.name;
    for (const [playerId, bot] of Object.entries(bots)) if (!map[playerId]) map[playerId] = bot.name;
    return map;
  }, [play?.players, bots]);
  const model = useMemo(() => play && play.hand_number !== "0" ? buildLiveTableModel(play, names) : null, [play, names]);
  const orderedHands = useMemo(() => sortHandSummaries(summaries, "hand_number"), [summaries]);

  useEffect(() => {
    if (viewMode !== "history" || historyHandNumber !== null || !orderedHands.length) return;
    setHistoryHandNumber(orderedHands[orderedHands.length - 1].hand_number);
  }, [viewMode, historyHandNumber, orderedHands]);

  const openHistory = () => {
    setViewMode("history");
    if (historyHandNumber === null && orderedHands.length) setHistoryHandNumber(orderedHands[orderedHands.length - 1].hand_number);
  };
  const openHistoryHand = (handNumber: number) => {
    setViewMode("history");
    setHistoryHandNumber(handNumber);
  };

  const leaveTable = async () => {
    if (!socket || !token || leaving) return;
    setLeaving(true);
    setLeaveError("");
    try {
      await socket.request("play.leave", { game_id: gameId, token });
      navigate(`/games/${gameId}`);
    } catch (caught) {
      setLeaving(false);
      setLeaveError(caught instanceof Error ? caught.message : "Could not leave the table");
    }
  };

  if (!token) {
    return <Shell>
      <div className="breadcrumb"><Link to="/play">PLAY</Link><span>/</span><span>TABLE #{gameId}</span></div>
      <section className="detail-heading">
        <div>
          <div className="eyebrow">PLAY / SESSION TOKEN</div>
          <h1>Play session not found in this browser</h1>
          <p>This table needs the local session token created when you took your seat.</p>
        </div>
      </section>
      <div className="empty compact">
        <span className="empty-icon">♠</span>
        <h2>Open this table from Play setup</h2>
        <p>Start a new session from the Play page, or open the saved completed-hand viewer for this game.</p>
        <div className="error-actions">
          <Link className="button primary" to="/play">Play with bots</Link>
          <Link className="button secondary" to={`/games/${gameId}`}>View completed hands</Link>
        </div>
      </div>
    </Shell>;
  }

  if (loading && !play) {
    return <Shell><div className="loading page-loading"><span className="spinner"/>Joining table…</div></Shell>;
  }

  if (!play) {
    return <Shell>
      <div className="breadcrumb"><Link to="/play">PLAY</Link><span>/</span><span>TABLE #{gameId}</span></div>
      <ErrorBox message={error || "Play session not found."}/>
      <div className="error-actions">
        <button type="button" className="button secondary" onClick={() => setRetryToken(value => value + 1)}>Retry</button>
        <Link className="button secondary" to="/play">Play with bots</Link>
        <Link className="text-link" to={`/games/${gameId}`}>View game</Link>
      </div>
    </Shell>;
  }

  const opponents = play.players.filter(player => !player.is_human).map(player => player.name);
  const streetLabel = STREET_LABELS[play.street as keyof typeof STREET_LABELS] ?? play.street;
  let announcement = `Hand ${play.hand_number}, ${streetLabel}, pot ${formatBigBlinds(play.pot, play.big_blind)}`;
  if (play.turn) announcement += ". Your turn";
  else if (play.actor_player_id) announcement += `. Waiting for ${names[play.actor_player_id] ?? `Player ${play.actor_player_id}`}`;
  if (play.result) announcement += `. ${model?.frame.description ?? "Hand complete"}`;
  if (connectionLost) announcement += ". Connection lost. Reconnecting";

  return <Shell>
    <div className="play-topbar">
      <div className="breadcrumb"><Link to="/play">PLAY</Link><span>/</span><span>TABLE #{play.game_id}</span></div>
      <div className="detail-heading-actions">
        <span className="connection-badge" role="status">{connectionLost ? "Reconnecting…" : "Live"}</span>
        <Status value={play.status}/>
        <button type="button" className="button secondary" onClick={() => void leaveTable()} disabled={leaving}>
          {leaving ? "Leaving…" : "Leave table"}
        </button>
      </div>
    </div>
    {connectionLost && <div className="notice" role="status">Connection lost. Reconnecting… Your pending turn stays open until you return.</div>}
    {play.failure && <ErrorBox message={play.failure}/>}
    {error && <ErrorBox message={error}/>}
    {leaveError && <ErrorBox message={leaveError}/>}
    <div className="play-layout">
      <section className="viewer-stage play-stage" aria-label="Play table">
        <div className="play-stage-header">
          <div className="play-table-heading">
            <h1>{play.hand_number !== "0" ? `Hand ${play.hand_number}` : "Play with bots"}</h1>
            <p>Blinds {formatBigBlinds(play.small_blind, play.big_blind)} / {formatBigBlinds(play.big_blind, play.big_blind)} · You{opponents.length ? ` vs ${opponents.join(", ")}` : ""}</p>
          </div>
          <div className="play-view-tabs" role="tablist" aria-label="Table view">
            <button
              type="button"
              role="tab"
              id="play-tab-live"
              aria-selected={viewMode === "live"}
              aria-controls="play-live-panel"
              className={viewMode === "live" ? "active" : ""}
              onClick={() => setViewMode("live")}
            >
              Live
            </button>
            <button
              type="button"
              role="tab"
              id="play-tab-history"
              aria-selected={viewMode === "history"}
              aria-controls="play-history-panel"
              className={viewMode === "history" ? "active" : ""}
              onClick={openHistory}
            >
              History
            </button>
          </div>
        </div>
        <div className="play-live-panel" id="play-live-panel" role="tabpanel" aria-labelledby="play-tab-live" hidden={viewMode !== "live"}>
          {play.hand_number === "0" ? <div className="loading"><span className="spinner"/>Waiting for the first hand…</div> : model ? <>
            <PokerTable model={model} bots={bots} heroPlayerId={play.human_player_id}/>
          </> : null}
          <PlayControls play={play} socket={socket} gameId={gameId} token={token} connectionLost={connectionLost}/>
        </div>
        <div className="play-history-panel" id="play-history-panel" role="tabpanel" aria-labelledby="play-tab-history" hidden={viewMode !== "history"}>
          <PlayHistory
            socket={socket}
            gameId={gameId}
            selectedHandNumber={historyHandNumber}
            summaries={summaries}
            names={names}
            bots={bots}
            heroPlayerId={play.human_player_id}
            active={viewMode === "history"}
            onSelectHand={openHistoryHand}
          />
        </div>
      </section>
    </div>
    <div className="sr-only" aria-live="polite" aria-atomic="true">{announcement}</div>
  </Shell>;
}
