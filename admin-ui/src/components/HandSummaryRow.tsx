import type { Ref } from "react";
import { Link } from "react-router-dom";
import type { Bot, HandSummary } from "../api";
import { formatBigBlinds } from "../hand/timeline";
import { BotAvatar } from "./BotAvatar";

const SUIT_SYMBOLS: Record<string, string> = { h: "♥", d: "♦", c: "♣", s: "♠" };

export function railCardLabel(card: string): string {
  const rank = card.slice(0, -1).replace("T", "10");
  return `${rank}${SUIT_SYMBOLS[card.slice(-1)] ?? ""}`;
}

export function HandSummaryRow({
  summary,
  names,
  bots,
  bigBlind,
  active = false,
  gameId,
  href,
  onSelect,
  rowRef,
  className = "",
  readOnly = false,
}: {
  summary: HandSummary;
  names: Record<string, string>;
  bots: Record<string, Bot>;
  bigBlind: bigint | string;
  active?: boolean;
  gameId?: string;
  href?: string;
  onSelect?: (handNumber: number) => void;
  rowRef?: Ref<HTMLButtonElement>;
  className?: string;
  readOnly?: boolean;
}) {
  const nameOf = (id: string) => names[id] ?? `Player ${id}`;
  const winnerIds = [...new Set(summary.awards.flatMap(award => award.winners))];
  const winnerNames = winnerIds.map(nameOf);
  const board = summary.board;
  const ariaLabel = `${gameId ? `Game ${gameId}, ` : ""}Hand ${summary.hand_number}${winnerNames.length ? `, winner ${winnerNames.join(" and ")}` : ""}, pot ${formatBigBlinds(summary.pot, bigBlind)}`;
  const gameLabel = gameId ? <span className="match-hand-game"><span className="id-label">GAME</span><strong>#{gameId}</strong></span> : null;
  const content = (
    <>
      {gameLabel}
      <span className="hand-number">{String(summary.hand_number).padStart(3, "0")}</span>
      <span className="hand-summary">
        <strong>
          {winnerIds.length ? (
            <span className="rail-winners">
              {winnerIds.map(id => <BotAvatar key={id} playerId={id} name={nameOf(id)} bots={bots} size={20} showBadge={false} />)}
              <span>{winnerNames.join(" & ")}</span>
            </span>
          ) : (
            "No awards yet"
          )}
        </strong>
        <small>
          {board.length ? (
            <span className="rail-board">
              {board.map((card, index) => (
                <span className={`rail-card suit-${card.slice(-1)}`} key={`${card}-${index}`}>{railCardLabel(card)}</span>
              ))}
            </span>
          ) : "No board yet"}
        </small>
      </span>
      <span className="hand-pot">{formatBigBlinds(summary.pot, bigBlind)}</span>
      {!readOnly && <span className="hand-arrow" aria-hidden="true">›</span>}
    </>
  );
  const classes = `hand-row ${active ? "active" : ""} ${className}`.trim();
  if (href) {
    return (
      <Link
        className={classes}
        to={href}
        data-game-id={gameId}
        data-hand-number={summary.hand_number}
        data-hand-uuid={summary.uuid}
        aria-label={ariaLabel}
      >
        {content}
      </Link>
    );
  }
  if (onSelect) {
    return (
      <button
        type="button"
        ref={rowRef}
        className={classes}
        aria-current={active ? "true" : undefined}
        aria-label={ariaLabel}
        onClick={() => onSelect(summary.hand_number)}
        data-hand-number={summary.hand_number}
        data-hand-uuid={summary.uuid}
      >
        {content}
      </button>
    );
  }
  return (
    <div className={classes} role="listitem" aria-label={ariaLabel} data-hand-number={summary.hand_number} data-hand-uuid={summary.uuid}>
      {content}
    </div>
  );
}
