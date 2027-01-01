import type { CSSProperties } from "react";
import type { Bot } from "../api";
import { awardShares, formatBigBlinds } from "../hand/timeline";
import type { TableFrame, TableModel } from "../poker/tableModel";
import { BotAvatar } from "./BotAvatar";
import { ChipStack } from "./ChipStack";
import { PlayingCard } from "./PlayingCard";

function dealerOffsets(cos: number, sin: number): { x: number; y: number } {
  if (Math.abs(sin) >= Math.abs(cos)) {
    return { x: 70, y: (sin >= 0 ? -1 : 1) * 59.5 };
  }
  return {
    x: cos >= 0 ? -114.5 : 114.5,
    y: sin === 0 ? -40 : (sin > 0 ? 40 : -40),
  };
}

function seatPosition(index: number, count: number, anchorBottom: boolean): CSSProperties {
  if (count <= 1) {
    const dealer = dealerOffsets(0, 1);
    return {
      left: "50%",
      top: "86%",
      ["--bet-x" as string]: "0px",
      ["--bet-y" as string]: "-84px",
      ["--dealer-x" as string]: `${dealer.x}px`,
      ["--dealer-y" as string]: `${dealer.y}px`,
    } as CSSProperties;
  }
  const angle = (((anchorBottom ? 90 : -90) + (360 * index) / count) * Math.PI) / 180;
  const cos = Math.cos(angle);
  const sin = Math.sin(angle);
  const verticalReach = sin > 0 ? 120 : 71;
  const betDistance = (140 * Math.abs(cos) + verticalReach * Math.abs(sin)) + 8;
  const dealer = dealerOffsets(cos, sin);
  return {
    left: `${50 + cos * 36}%`,
    top: `${50 + sin * 40}%`,
    ["--bet-x" as string]: `${(-cos * betDistance).toFixed(1)}px`,
    ["--bet-y" as string]: `${(-sin * betDistance).toFixed(1)}px`,
    ["--dealer-x" as string]: `${dealer.x}px`,
    ["--dealer-y" as string]: `${dealer.y}px`,
  } as CSSProperties;
}

function blindLabel(frame: TableFrame, playerId: string): string | null {
  const blind = frame.blinds.find(item => item.playerId === playerId);
  if (!blind) return null;
  return blind.big ? "BB" : "SB";
}

export function PokerTable({ model, bots, heroPlayerId }: { model: TableModel; bots: Record<string, Bot>; heroPlayerId?: string | null }) {
  const frame = model.frame;
  const nameOf = (id: string) => model.players.find(player => player.playerId === id)?.name ?? `Player ${id}`;
  const folded = new Set(frame.folded);
  const allIn = new Set(frame.allIn);
  const winners = new Set(frame.winners);
  const boardSlots = Array.from({ length: 5 }, (_, index) => frame.board[index]);
  const sortedSeats = [...model.players].sort((left, right) => left.seat - right.seat);
  const heroIndex = heroPlayerId ? sortedSeats.findIndex(player => player.playerId === heroPlayerId) : -1;
  const seats = heroIndex > 0 ? [...sortedSeats.slice(heroIndex), ...sortedSeats.slice(0, heroIndex)] : sortedSeats;
  const anchorBottom = heroIndex >= 0;
  const awardAmounts = new Map<string, bigint>();
  if (frame.isResult) {
    for (const award of frame.awards) {
      for (const share of awardShares(award)) {
        awardAmounts.set(share.playerId, (awardAmounts.get(share.playerId) ?? 0n) + share.amount);
      }
    }
  }

  return (
    <div className="table-stage" data-frame-kind={frame.kind} data-frame-index={frame.index} data-result={frame.isResult ? "true" : "false"}>
      <div className="poker-table-felt" aria-hidden="true" />
      <div className="table-center">
        <div className="board-row" role="group" aria-label="Community board">
          {boardSlots.map((card, index) => <PlayingCard key={`${card ?? "empty"}-${index}`} card={card} empty={!card} size="lg" />)}
        </div>
        <div className="table-pot">
          <span className="id-label">POT</span>
          <strong data-testid="table-pot">{formatBigBlinds(frame.pot, model.bigBlind)}</strong>
        </div>
        <div className="table-callout-slot">
          {frame.description && frame.kind === "result" && (
            <div className="table-callout" data-testid="table-callout">
              {frame.description}
            </div>
          )}
        </div>
      </div>
      {seats.map((player, index) => {
        const id = player.playerId;
        const isActor = frame.actorId === id;
        const isWinner = winners.has(id);
        const isFolded = folded.has(id);
        const isAllIn = allIn.has(id);
        const contribution = frame.contributions[id] ?? 0n;
        const awardAmount = awardAmounts.get(id) ?? 0n;
        const holes = (model.holeCards[id] ?? []).slice(0, 2);
        const blind = blindLabel(frame, id);
        const state = isWinner ? "winner" : isActor ? "active" : isFolded ? "folded" : "default";
        const classes = ["table-seat", isActor ? "seat-active" : "", isFolded ? "seat-folded" : "", isAllIn ? "seat-all-in" : "", isWinner ? "seat-winner" : ""].filter(Boolean).join(" ");
        return (
          <div
            className={classes}
            key={id}
            style={seatPosition(index, seats.length, anchorBottom)}
            data-player-id={id}
            data-seat={player.seat}
            data-hero={id === heroPlayerId ? "true" : undefined}
            data-seat-state={isWinner ? "winner" : isFolded ? "folded" : isAllIn ? "all-in" : isActor ? "active" : "default"}
          >
            <div className="seat-cards" data-testid={`hole-cards-${id}`} aria-label={`${nameOf(id)} hole cards`}>
              {holes.length
                ? holes.map((card, cardIndex) => <PlayingCard key={`${card}-${cardIndex}`} card={card} size="lg" />)
                : [0, 1].map(cardIndex => <PlayingCard key={cardIndex} faceDown size="lg" />)}
            </div>
            <div className="seat-box">
              <div className="seat-identity">
                <BotAvatar playerId={id} name={nameOf(id)} bots={bots} size={34} state={state} />
                <div className="seat-name">
                  <strong>{nameOf(id)}</strong>
                  <small>SEAT {String(player.seat + 1).padStart(2, "0")}</small>
                </div>
              </div>
              <div className="seat-info">
                <div className="seat-stack" data-testid={`seat-stack-${id}`} aria-label={`${nameOf(id)} stack ${formatBigBlinds(frame.stacks[id] ?? 0n, model.bigBlind)}`}>
                  <strong>{formatBigBlinds(frame.stacks[id] ?? 0n, model.bigBlind)}</strong>
                </div>
                <div className="seat-markers">
                  {blind && <span className="seat-marker blind-marker" title={blind === "BB" ? "Big blind" : "Small blind"}>{blind}</span>}
                  {isActor && <span className="seat-status active-status">ACTING</span>}
                  {isFolded && <span className="seat-status folded-status">FOLDED</span>}
                  {isAllIn && <span className="seat-status allin-status">ALL IN</span>}
                  {isWinner && <span className="seat-status winner-status">WINNER</span>}
                </div>
              </div>
            </div>
            {id === model.buttonPlayerId && <span className="seat-marker dealer-marker" title="Dealer button" aria-label="Dealer button">D</span>}
            {contribution > 0n && !frame.isResult && (
              <div className="seat-bet" data-testid={`seat-bet-${id}`} data-bet-amount={contribution.toString()}>
                <ChipStack amount={contribution} bigBlind={model.bigBlind} />
              </div>
            )}
            {frame.isResult && awardAmount > 0n && (
              <div className="seat-bet seat-award" data-testid={`seat-award-${id}`} data-award-amount={awardAmount.toString()} aria-label={`${nameOf(id)} wins ${formatBigBlinds(awardAmount, model.bigBlind)}`}>
                <ChipStack amount={awardAmount} bigBlind={model.bigBlind} />
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
