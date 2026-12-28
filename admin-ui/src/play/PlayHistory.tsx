import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { AdminSocket, Bot, HandDetail, HandSummary } from "../api";
import { ErrorBox } from "../components/Layout";
import { PokerTable } from "../components/PokerTable";
import {
  buildHandTimeline,
  clampFrameIndex,
  nextFrameIndex,
  nextStreetFrameIndex,
  previousFrameIndex,
  previousStreetFrameIndex,
  sortHandSummaries,
  tableModelFromTimeline,
} from "../hand/timeline";
import { ReplayControls } from "../viewer/ReplayControls";

export function PlayHistory({
  socket,
  gameId,
  selectedHandNumber,
  summaries,
  names,
  bots,
  heroPlayerId,
  active,
  onSelectHand,
}: {
  socket: AdminSocket | undefined;
  gameId: string;
  selectedHandNumber: number | null;
  summaries: HandSummary[];
  names: Record<string, string>;
  bots: Record<string, Bot>;
  heroPlayerId: string;
  active: boolean;
  onSelectHand: (handNumber: number) => void;
}) {
  const [detailState, setDetailState] = useState<{ handNumber: number; hand: HandDetail } | null>(null);
  const [detailError, setDetailError] = useState("");
  const [frameIndex, setFrameIndex] = useState(0);
  const [retryToken, setRetryToken] = useState(0);
  const cacheRef = useRef(new Map<number, HandDetail>());

  useEffect(() => {
    if (!socket || selectedHandNumber === null) return;
    let cancelled = false;
    setDetailError("");
    setFrameIndex(0);
    const cached = cacheRef.current.get(selectedHandNumber);
    if (cached) {
      setDetailState({ handNumber: selectedHandNumber, hand: cached });
      return;
    }
    setDetailState(null);
    void socket.request<{ hand: HandDetail }>("hands.get", { game_id: gameId, hand_number: selectedHandNumber })
      .then(body => {
        if (cancelled) return;
        cacheRef.current.set(selectedHandNumber, body.hand);
        setDetailState({ handNumber: selectedHandNumber, hand: body.hand });
        setDetailError("");
      })
      .catch(caught => {
        if (cancelled) return;
        setDetailError(caught instanceof Error ? caught.message : "Unable to load hand");
      });
    return () => { cancelled = true; };
  }, [socket, gameId, selectedHandNumber, retryToken]);

  const activeDetail = detailState && detailState.handNumber === selectedHandNumber ? detailState.hand : null;
  const selectedSummary = selectedHandNumber === null ? undefined : summaries.find(summary => summary.hand_number === selectedHandNumber);
  const timeline = useMemo(() => (activeDetail ? buildHandTimeline(activeDetail, names) : null), [activeDetail, names]);
  const safeFrameIndex = timeline ? clampFrameIndex(timeline, frameIndex) : 0;
  const frame = timeline ? timeline.frames[safeFrameIndex] : null;
  const tableModel = useMemo(() => (timeline && frame ? tableModelFromTimeline(timeline, frame, names) : null), [timeline, frame, names]);

  const goToFrame = useCallback((index: number) => {
    if (!timeline) return;
    setFrameIndex(clampFrameIndex(timeline, index));
  }, [timeline]);

  useEffect(() => {
    if (!active || selectedHandNumber === null || !timeline) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.altKey || event.metaKey) return;
      const target = event.target as HTMLElement | null;
      if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.tagName === "SELECT" || target.isContentEditable)) return;
      if (event.key === "ArrowUp" || event.key === "ArrowDown") {
        const ordered = sortHandSummaries(summaries, "hand_number");
        const index = ordered.findIndex(item => item.hand_number === selectedHandNumber);
        const nextIndex = event.key === "ArrowUp" ? index - 1 : index + 1;
        if (index < 0 || nextIndex < 0 || nextIndex >= ordered.length) return;
        event.preventDefault();
        onSelectHand(ordered[nextIndex].hand_number);
        return;
      }
      const current = clampFrameIndex(timeline, frameIndex);
      let targetIndex: number | null = null;
      if (event.key === "ArrowLeft" && !event.shiftKey) targetIndex = previousFrameIndex(timeline, current);
      else if (event.key === "ArrowRight" && !event.shiftKey) targetIndex = nextFrameIndex(timeline, current);
      else if (event.key === "ArrowLeft" && event.shiftKey) targetIndex = previousStreetFrameIndex(timeline, current);
      else if (event.key === "ArrowRight" && event.shiftKey) targetIndex = nextStreetFrameIndex(timeline, current);
      if (targetIndex === null || targetIndex === current) return;
      event.preventDefault();
      goToFrame(targetIndex);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active, selectedHandNumber, timeline, frameIndex, goToFrame, summaries, onSelectHand]);

  if (selectedHandNumber === null) {
    return <div className="play-history" data-testid="play-history">
      <div className="empty compact">
        <span className="empty-icon">♠</span>
        <h2>No completed hands yet</h2>
        <p>Finished hands appear here for replay while you play.</p>
      </div>
    </div>;
  }

  const selectedButton = selectedSummary ? names[selectedSummary.button_player_id] : null;
  return <div className="play-history" data-testid="play-history">
    <div className="viewer-stage-header play-history-header">
      <div>
        <div className="eyebrow">HAND {String(selectedHandNumber).padStart(3, "0")}</div>
        <h2>{selectedButton ? `Button: ${selectedButton}` : `Hand ${selectedHandNumber}`}</h2>
      </div>
      <span className="detail-hand-id" data-testid="play-history-uuid" title="Hand UUID">UUID {activeDetail?.uuid ?? selectedSummary?.uuid ?? "—"}</span>
    </div>
    {activeDetail && timeline && frame && tableModel ? <>
      <PokerTable model={tableModel} bots={bots} heroPlayerId={heroPlayerId}/>
      <ReplayControls timeline={timeline} frame={frame} frameIndex={safeFrameIndex} onFrame={goToFrame} names={names} bots={bots}/>
    </> : detailError ? <div className="stage-error">
      <ErrorBox message={detailError}/>
      <button type="button" className="button secondary" onClick={() => setRetryToken(value => value + 1)}>Retry hand</button>
    </div> : <div className="loading"><span className="spinner"/>Loading hand…</div>}
  </div>;
}
