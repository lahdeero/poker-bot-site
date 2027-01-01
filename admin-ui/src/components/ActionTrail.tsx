import { useEffect, useRef } from "react";
import type { Bot } from "../api";
import { actionLabel, formatBigBlinds } from "../hand/timeline";
import type { TableFrame, TableStreet } from "../poker/tableModel";
import { BotAvatar } from "./BotAvatar";

export const STREET_LABELS: Record<TableStreet, string> = {
  preflop: "Preflop",
  flop: "Flop",
  turn: "Turn",
  river: "River",
  result: "Result",
};

export function trailTitle(frame: TableFrame) {
  if (frame.kind === "preflop_start") return "Preflop start";
  if (frame.kind === "board") {
    return frame.board.length ? (
      <span className="trail-board">
        {frame.board.map((card, index) => (
          <span className={`trail-card suit-${card.slice(-1)}`} key={`${card}-${index}`}>{card}</span>
        ))}
      </span>
    ) : "Board";
  }
  if (frame.kind === "result") return "Hand result";
  return actionLabel(frame.action?.kind ?? "action");
}

export function trailDetail(frame: TableFrame, nameOf: (id: string) => string, bigBlind: bigint | string): string {
  if (frame.kind === "preflop_start") return `Pot ${formatBigBlinds(frame.pot, bigBlind)}`;
  if (frame.kind === "board") return `Pot ${formatBigBlinds(frame.pot, bigBlind)}`;
  if (frame.kind === "result") return `${formatBigBlinds(frame.pot, bigBlind)} pot · ${frame.winners.map(nameOf).join(", ") || "No winner"}`;
  const pending = Object.values(frame.contributions).reduce((sum, amount) => sum + amount, 0n);
  return pending > 0n ? `Pot ${formatBigBlinds(frame.pot, bigBlind)} · bets ${formatBigBlinds(pending, bigBlind)}` : `Pot ${formatBigBlinds(frame.pot, bigBlind)}`;
}

export function ActionTrail({
  frames,
  activeIndex,
  onSelect,
  names,
  bots,
  bigBlind,
  autoScroll = true,
}: {
  frames: TableFrame[];
  activeIndex: number;
  onSelect?: (index: number) => void;
  names: Record<string, string>;
  bots: Record<string, Bot>;
  bigBlind: bigint | string;
  autoScroll?: boolean;
}) {
  const containerRef = useRef<HTMLDivElement>(null);
  const nameOf = (id: string) => names[id] ?? `Player ${id}`;
  const groups: { street: TableStreet; frames: TableFrame[] }[] = [];
  for (const item of frames) {
    const last = groups[groups.length - 1];
    if (last && last.street === item.street) last.frames.push(item);
    else groups.push({ street: item.street, frames: [item] });
  }

  useEffect(() => {
    if (!autoScroll) return;
    const container = containerRef.current;
    const active = container?.querySelector<HTMLElement>(".trail-item.active");
    if (!container || !active) return;
    const containerRect = container.getBoundingClientRect();
    const activeRect = active.getBoundingClientRect();
    if (activeRect.top < containerRect.top) container.scrollTop += activeRect.top - containerRect.top;
    else if (activeRect.bottom > containerRect.bottom) container.scrollTop += activeRect.bottom - containerRect.bottom;
  }, [activeIndex, frames.length, autoScroll]);

  return (
    <div className="action-trail" aria-label="Public action trail" ref={containerRef}>
      {groups.map(group => (
        <div className="trail-group" key={group.street} data-street={group.street}>
          <span className="trail-street">{STREET_LABELS[group.street]}</span>
          <div className="trail-items">
            {group.frames.map(item => {
              const active = item.index === activeIndex;
              const content = (
                <>
                  <span className="trail-main">
                    {item.actorId && <BotAvatar playerId={item.actorId} name={nameOf(item.actorId)} bots={bots} size={20} showBadge={false}/>}
                    <strong>{trailTitle(item)}</strong>
                  </span>
                  <small>{trailDetail(item, nameOf, bigBlind)}</small>
                </>
              );
              if (onSelect) {
                return (
                  <button
                    type="button"
                    key={item.index}
                    className={`trail-item ${active ? "active" : ""}`}
                    aria-current={active ? "step" : undefined}
                    onClick={() => onSelect(item.index)}
                  >
                    {content}
                  </button>
                );
              }
              return (
                <div key={item.index} className={`trail-item ${active ? "active" : ""}`} aria-current={active ? "step" : undefined}>
                  {content}
                </div>
              );
            })}
          </div>
        </div>
      ))}
    </div>
  );
}
