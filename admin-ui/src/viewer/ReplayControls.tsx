import type { Bot } from "../api";
import { ActionTrail, STREET_LABELS } from "../components/ActionTrail";
import type { HandTimeline } from "../hand/timeline";
import {
  currentStreetLabel,
  nextFrameIndex,
  nextStreetFrameIndex,
  previousFrameIndex,
  previousStreetFrameIndex,
} from "../hand/timeline";

export function ReplayControls({
  timeline,
  frame,
  frameIndex,
  onFrame,
  names,
  bots,
}: {
  timeline: HandTimeline;
  frame: HandTimeline["frames"][number];
  frameIndex: number;
  onFrame: (index: number) => void;
  names: Record<string, string>;
  bots: Record<string, Bot>;
}) {
  const previousFrame = previousFrameIndex(timeline, frameIndex);
  const followingFrame = nextFrameIndex(timeline, frameIndex);
  const previousStreet = previousStreetFrameIndex(timeline, frameIndex);
  const followingStreet = nextStreetFrameIndex(timeline, frameIndex);

  return (
    <div className="replay-controls">
      <div className="control-row">
        <div className="step-cluster" aria-label="Small steps">
          <button
            type="button"
            className="control-button"
            aria-label="Previous action or board step"
            disabled={previousFrame === null}
            onClick={() => previousFrame !== null && onFrame(previousFrame)}
            data-testid="previous-step"
          >
            ← Previous step
          </button>
          <div className="step-readout" aria-live="off">
            <strong>Step {frameIndex + 1} / {timeline.frames.length}</strong>
            <small>{currentStreetLabel(frame)}</small>
          </div>
          <button
            type="button"
            className="control-button"
            aria-label="Next action or board step"
            disabled={followingFrame === null}
            onClick={() => followingFrame !== null && onFrame(followingFrame)}
            data-testid="next-step"
          >
            Next step →
          </button>
        </div>
        <div className="street-cluster" aria-label="Street navigation">
          <button
            type="button"
            className="control-button compact"
            aria-label="Previous street"
            disabled={previousStreet === null}
            onClick={() => previousStreet !== null && onFrame(previousStreet)}
            data-testid="previous-street"
          >
            ← Street
          </button>
          <div className="street-tabs" role="tablist" aria-label="Streets">
            {timeline.streetBoundaries.map(boundary => {
              const active = boundary.street === frame.street;
              return (
                <button
                  type="button"
                  role="tab"
                  key={boundary.street}
                  className={active ? "active" : ""}
                  aria-selected={active}
                  onClick={() => onFrame(boundary.frameIndex)}
                >
                  {STREET_LABELS[boundary.street]}
                </button>
              );
            })}
          </div>
          <button
            type="button"
            className="control-button compact"
            aria-label="Next street"
            disabled={followingStreet === null}
            onClick={() => followingStreet !== null && onFrame(followingStreet)}
            data-testid="next-street"
          >
            Street →
          </button>
        </div>
      </div>
      <div className="trail-heading">
        <span className="id-label">ACTION TRAIL</span>
        <span className="keyboard-legend">←/→ Step · ↑/↓ Hand · Shift+←/→ Street</span>
      </div>
      <ActionTrail frames={timeline.frames} activeIndex={frameIndex} onSelect={onFrame} names={names} bots={bots} bigBlind={timeline.bigBlind} autoScroll={false} />
    </div>
  );
}
