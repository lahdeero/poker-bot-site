import { useEffect, useMemo, useRef, useState } from "react";
import { Link } from "react-router-dom";
import type { AdminSocket, PlayState } from "../api";
import { STREET_LABELS } from "../components/ActionTrail";
import { parseChips } from "../hand/timeline";
import { actionPayload, deriveLegalControls, validateActionTotal, type PlayMoveKind } from "./playControls";

function winnerText(play: PlayState, nameOf: (id: string) => string): string {
  const result = play.result;
  if (!result) return "";
  const names = result.winners.length ? result.winners.map(nameOf) : [...new Set(result.awards.flatMap(award => award.winners))].map(nameOf);
  if (!names.length) return "Hand completed";
  const total = result.awards.reduce((sum, award) => sum + parseChips(award.amount), 0n);
  return `${names.join(" & ")} ${names.length > 1 ? "win" : "wins"} ${total.toString()}`;
}

export function PlayControls({
  play,
  socket,
  gameId,
  token,
  connectionLost,
}: {
  play: PlayState;
  socket: AdminSocket | undefined;
  gameId: string;
  token: string;
  connectionLost: boolean;
}) {
  const [raiseInput, setRaiseInput] = useState("");
  const [actionError, setActionError] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [actionSentFor, setActionSentFor] = useState<string | null>(null);
  const [continueSubmitting, setContinueSubmitting] = useState(false);
  const [continueError, setContinueError] = useState("");
  const [awaitingNext, setAwaitingNext] = useState(false);
  const promptRef = useRef<HTMLDivElement>(null);
  const nameOf = (id: string) => play.players.find(player => player.player_id === id)?.name ?? `Player ${id}`;
  const hero = play.players.find(player => player.player_id === play.human_player_id);
  const currentBet = useMemo(() => play.players.reduce((max, player) => {
    const value = parseChips(player.street_contribution);
    return value > max ? value : max;
  }, 0n), [play.players]);
  const controls = useMemo(() => play.turn ? deriveLegalControls(play.turn.legal_actions, {
    currentBet: currentBet.toString(),
    heroStack: hero?.stack ?? "0",
    heroStreetContribution: hero?.street_contribution ?? "0",
  }) : null, [play.turn, currentBet, hero?.stack, hero?.street_contribution]);
  const turnRequestId = play.turn?.request_id ?? null;
  const ended = play.status === "completed" || play.status === "stopped" || play.status === "failed";

  useEffect(() => {
    if (!turnRequestId) return;
    setRaiseInput(controls?.defaultTotal ?? "");
    setActionError("");
    setActionSentFor(null);
    setSubmitting(false);
    if (typeof promptRef.current?.focus === "function") promptRef.current.focus({ preventScroll: true });
  }, [turnRequestId, controls?.defaultTotal]);

  useEffect(() => {
    if (!play.result) {
      setAwaitingNext(false);
      setContinueError("");
    }
  }, [play.result]);

  useEffect(() => {
    if (!socket || !play.result || !play.pending_next_hand || connectionLost || awaitingNext || continueSubmitting) return;
    const timer = window.setTimeout(() => {
      setContinueSubmitting(true);
      setContinueError("");
      void socket.request("play.continue", { game_id: gameId, token })
        .then(() => setAwaitingNext(true))
        .catch(caught => setContinueError(caught instanceof Error ? caught.message : "Could not start the next hand"))
        .finally(() => setContinueSubmitting(false));
    }, 1500);
    return () => window.clearTimeout(timer);
  }, [socket, play.result, play.pending_next_hand, connectionLost, awaitingNext, continueSubmitting, gameId, token]);

  const submitMove = async (kind: PlayMoveKind) => {
    if (!socket || !play.turn || submitting || actionSentFor === play.turn.request_id || connectionLost) return;
    let action: { kind: PlayMoveKind; total?: string };
    if (kind === "bet" || kind === "raise_to") {
      const validation = validateActionTotal(raiseInput, kind, play.turn.legal_actions, currentBet);
      if (!validation.ok) {
        setActionError(validation.error);
        return;
      }
      action = actionPayload(kind, validation.total);
    } else {
      action = actionPayload(kind);
    }
    setSubmitting(true);
    setActionError("");
    setActionSentFor(play.turn.request_id);
    try {
      await socket.request("play.act", { game_id: gameId, token, request_id: play.turn.request_id, action });
    } catch (caught) {
      setActionSentFor(null);
      setActionError(caught instanceof Error ? caught.message : "Could not send your action");
    } finally {
      setSubmitting(false);
    }
  };

  if (ended) {
    return (
      <section className="play-flow-panel" aria-label="Session summary">
        <div className="eyebrow">{play.status === "failed" ? "SESSION FAILED" : "SESSION ENDED"}</div>
        <h2>{play.status === "failed" ? "Game failed" : play.status === "stopped" ? "Session ended" : "Session complete"}</h2>
        <p>{play.status === "failed" ? "The game stopped because of a server-side failure. Completed hands remain available to review." : "This table is closed. Completed hands remain available to review in the game viewer."}</p>
        <div className="play-links">
          <Link className="button primary" to={`/games/${gameId}`}>View hands</Link>
          <Link className="button secondary" to="/matches">Matches</Link>
          <Link className="button secondary" to="/play">Play again</Link>
        </div>
      </section>
    );
  }

  if (play.result) {
    return (
      <section className="play-flow-panel" aria-label="Hand result">
        <div className="eyebrow">HAND {play.hand_number} COMPLETE</div>
        <h2>{winnerText(play, nameOf)}</h2>
        {play.pending_next_hand ? <>
          <p>The next hand starts automatically.</p>
          <div className="loading" role="status"><span className="spinner"/>{awaitingNext || continueSubmitting ? "Dealing next hand…" : "Starting next hand…"}</div>
          {continueError && <div className="error" role="alert">{continueError}</div>}
        </> : <div className="loading"><span className="spinner"/>Finishing session…</div>}
      </section>
    );
  }

  if (play.turn && controls) {
    const disabled = submitting || actionSentFor === play.turn.request_id || connectionLost;
    return (
      <section className="play-turn" aria-label="Your turn">
        <div className="play-turn-prompt" ref={promptRef} tabIndex={-1} data-request-id={play.turn.request_id}>
          <strong>Your turn</strong>
          <span>{STREET_LABELS[play.street as keyof typeof STREET_LABELS] ?? play.street} · pot {play.pot}{currentBet > 0n ? ` · to call ${controls.toCall}` : ""}</span>
        </div>
        <div className="play-actions">
          {controls.canFold && <button type="button" className="play-action secondary" disabled={disabled} onClick={() => void submitMove("fold")}>Fold</button>}
          {controls.canCheck && <button type="button" className="play-action primary" disabled={disabled} onClick={() => void submitMove("check")}>Check</button>}
          {controls.canCall && <button type="button" className="play-action primary" disabled={disabled} onClick={() => void submitMove("call")}>Call {controls.toCall}</button>}
          {(controls.canBet || controls.canRaise) && controls.raiseKind && (
            <div className="play-raise-control">
              <label>
                {controls.raiseLabel} total
                <input
                  type="number"
                  inputMode="numeric"
                  min={controls.minRaiseTo ?? undefined}
                  max={controls.maxRaiseTo ?? undefined}
                  value={raiseInput}
                  onChange={event => setRaiseInput(event.target.value)}
                  disabled={disabled}
                />
              </label>
              <div className="play-raise-buttons">
                <button type="button" className="play-action primary" disabled={disabled} onClick={() => void submitMove(controls.raiseKind!)}>{controls.raiseLabel}</button>
                <button type="button" className="play-quick" disabled={disabled || !controls.minRaiseTo} onClick={() => setRaiseInput(controls.minRaiseTo ?? "")}>Min</button>
                <button type="button" className="play-quick" disabled={disabled || !controls.maxRaiseTo} onClick={() => setRaiseInput(controls.maxRaiseTo ?? "")}>Max</button>
              </div>
              <small className="play-range">Min {controls.minRaiseTo ?? "—"} · Max {controls.maxRaiseTo ?? "—"} chips</small>
            </div>
          )}
          {controls.canAllIn && <button type="button" className="play-action secondary" disabled={disabled} onClick={() => void submitMove("all_in")}>All-in</button>}
        </div>
        {actionError && <div className="error" role="alert">{actionError}</div>}
      </section>
    );
  }

  const actorName = play.actor_player_id && play.actor_player_id !== play.human_player_id ? nameOf(play.actor_player_id) : null;
  return (
    <section className="play-flow-panel play-waiting" aria-label="Table status" role="status">
      <span className="spinner"/>
      <div>
        <strong>{play.actor_player_id === play.human_player_id ? "Preparing your turn…" : actorName ? `Waiting for ${actorName}…` : play.hand_number === "0" ? "Waiting for the first hand…" : "Waiting for the next action…"}</strong>
        <p>{connectionLost ? "Reconnecting to the table. Your pending turn will resume automatically." : "The table updates automatically after every action."}</p>
      </div>
    </section>
  );
}
