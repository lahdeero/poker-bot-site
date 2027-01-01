import type { PlayLegalActions } from "../api";
import { formatBigBlinds, parseBigBlindsToChips, parseChips } from "../hand/timeline.ts";

export type PlayMoveKind = "fold" | "check" | "call" | "bet" | "raise_to" | "all_in";

export type LegalControlState = {
  canFold: boolean;
  canCheck: boolean;
  canCall: boolean;
  canBet: boolean;
  canRaise: boolean;
  toCall: string;
  minRaiseTo: string | null;
  maxRaiseTo: string | null;
  raiseKind: "bet" | "raise_to" | null;
  raiseLabel: string;
  defaultTotal: string;
};

export function deriveLegalControls(
  legal: PlayLegalActions,
  options: { currentBet?: string; heroStack?: string; heroStreetContribution?: string; street?: string; pot?: string } = {},
): LegalControlState {
  const toCall = parseChips(legal.to_call);
  const currentBet = options.currentBet !== undefined ? parseChips(options.currentBet) : toCall > 0n ? 1n : 0n;
  const hasRaise = legal.min_raise_to !== null && legal.max_raise_to !== null;
  const canBet = hasRaise && currentBet === 0n;
  const canRaise = hasRaise && currentBet > 0n;
  let defaultTotal = legal.min_raise_to ?? "";
  const postflop = options.street === "flop" || options.street === "turn" || options.street === "river";
  if (canBet && postflop && legal.min_raise_to !== null && legal.max_raise_to !== null) {
    const min = parseChips(legal.min_raise_to);
    const max = parseChips(legal.max_raise_to);
    const halfPot = parseChips(options.pot) / 2n;
    const target = halfPot < min ? min : halfPot > max ? max : halfPot;
    defaultTotal = target.toString();
  }
  return {
    canFold: legal.can_fold,
    canCheck: legal.can_check,
    canCall: legal.can_call,
    canBet,
    canRaise,
    toCall: legal.to_call,
    minRaiseTo: legal.min_raise_to,
    maxRaiseTo: legal.max_raise_to,
    raiseKind: canBet ? "bet" : canRaise ? "raise_to" : null,
    raiseLabel: canBet ? "Bet" : "Raise to",
    defaultTotal,
  };
}

export type TotalValidation = { ok: true; total: string } | { ok: false; error: string };

export function validateActionTotal(raw: string, kind: "bet" | "raise_to", legal: PlayLegalActions, currentBet: bigint, bigBlind: bigint | string): TotalValidation {
  const parsed = parseBigBlindsToChips(raw, bigBlind);
  if (!parsed.ok) {
    return {
      ok: false,
      error: parsed.error === "format" ? "Enter a total in big blinds." : `Enter a total in ${formatBigBlinds(1n, bigBlind)} steps.`,
    };
  }
  if (kind === "bet" && currentBet !== 0n) return { ok: false, error: "Use Raise to when there is already a bet." };
  if (kind === "raise_to" && currentBet === 0n) return { ok: false, error: "Use Bet when there is no bet yet." };
  if (legal.min_raise_to === null || legal.max_raise_to === null) return { ok: false, error: "That action is not legal right now." };
  const min = parseChips(legal.min_raise_to);
  const max = parseChips(legal.max_raise_to);
  if (parsed.chips < min || parsed.chips > max) return { ok: false, error: `Total must be between ${formatBigBlinds(min, bigBlind)} and ${formatBigBlinds(max, bigBlind)}.` };
  return { ok: true, total: parsed.chips.toString() };
}

export function actionPayload(kind: PlayMoveKind, total?: string): { kind: PlayMoveKind; total?: string } {
  if (kind === "bet" || kind === "raise_to") return { kind, total: total ?? "" };
  return { kind };
}
