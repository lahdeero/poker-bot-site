import { useEffect, useRef } from "react";
import type { RefObject } from "react";
import type { Bot, HandSummary } from "../api";
import { HandSummaryRow } from "../components/HandSummaryRow";
import { sortHandSummaries, type HandSortMode } from "../hand/timeline";

export function HandRail({
  summaries,
  selectedHandNumber,
  onSelect,
  names,
  bots,
  bigBlind,
  hasOlder,
  hasNewer,
  onLoadOlder,
  onLoadNewer,
  onJumpNewest,
  sort,
  onSortChange,
  loading,
  railRef,
}: {
  summaries: HandSummary[];
  selectedHandNumber: number | null;
  onSelect: (handNumber: number) => void;
  names: Record<string, string>;
  bots: Record<string, Bot>;
  bigBlind: bigint | string;
  hasOlder: boolean;
  hasNewer: boolean;
  onLoadOlder: () => void;
  onLoadNewer: () => void;
  onJumpNewest: () => void;
  sort: HandSortMode;
  onSortChange: (sort: HandSortMode) => void;
  loading: "older" | "newer" | null;
  railRef: RefObject<HTMLElement | null>;
}) {
  const selectedRowRef = useRef<HTMLButtonElement>(null);
  const orderedSummaries = sortHandSummaries(summaries, sort);

  useEffect(() => {
    const row = selectedRowRef.current;
    if (row && typeof row.scrollIntoView === "function") {
      row.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }, [selectedHandNumber, summaries.length, sort]);

  return (
    <aside className="hand-rail" ref={railRef} aria-label="Hand browser">
      <div className="rail-heading">
        <div>
          <div className="eyebrow">HAND HISTORY</div>
          <h2>Hands <span className="rail-count">{summaries.length}{hasOlder || hasNewer ? "+" : ""}</span></h2>
        </div>
        {hasNewer && (
          <button type="button" className="rail-jump" onClick={onJumpNewest} aria-label="Jump to newest hand">
            Newest ↓
          </button>
        )}
      </div>
      <div className="rail-sort" role="group" aria-label="Sort hands">
        <button
          type="button"
          className={sort === "hand_number" ? "active" : ""}
          aria-pressed={sort === "hand_number"}
          onClick={() => onSortChange("hand_number")}
        >
          Hand #
        </button>
        <button
          type="button"
          className={sort === "pot" ? "active" : ""}
          aria-pressed={sort === "pot"}
          onClick={() => onSortChange("pot")}
        >
          Pot size
        </button>
      </div>
      {hasOlder && (
        <button type="button" className="rail-page-button" onClick={onLoadOlder} disabled={loading !== null}>
          {loading === "older" ? "Loading older…" : "↑ Load older hands"}
        </button>
      )}
      <div className="rail-rows" aria-label="Hands">
        {orderedSummaries.length ? orderedSummaries.map(summary => (
          <HandSummaryRow
            key={summary.hand_number}
            summary={summary}
            names={names}
            bots={bots}
            bigBlind={bigBlind}
            active={summary.hand_number === selectedHandNumber}
            onSelect={onSelect}
            rowRef={summary.hand_number === selectedHandNumber ? selectedRowRef : undefined}
          />
        )) : (
          <div className="rail-empty">No displayable hands yet.</div>
        )}
      </div>
      {hasNewer && (
        <button type="button" className="rail-page-button" onClick={onLoadNewer} disabled={loading !== null}>
          {loading === "newer" ? "Loading newer…" : "Load newer hands ↓"}
        </button>
      )}
    </aside>
  );
}
