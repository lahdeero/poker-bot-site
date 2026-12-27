import type { HandAward } from "../api";

export type TableStreet = "preflop" | "flop" | "turn" | "river" | "result";
export type TableFrameKind = "preflop_start" | "action" | "board" | "result";

export type TableBlind = { playerId: string; amount: bigint; big: boolean };
export type TableAction = { kind: string; playerId: string; paid: bigint; total: bigint | null };

export type TableFrame = {
  index: number;
  kind: TableFrameKind;
  street: TableStreet;
  board: string[];
  stacks: Record<string, bigint>;
  contributions: Record<string, bigint>;
  pot: bigint;
  folded: string[];
  allIn: string[];
  blinds: TableBlind[];
  actorId: string | null;
  action: TableAction | null;
  awards: HandAward[];
  winners: string[];
  isResult: boolean;
  boardDealt: boolean;
  description: string;
};

export type TablePlayer = { playerId: string; seat: number; name: string };

export type TableModel = {
  players: TablePlayer[];
  buttonPlayerId: string;
  smallBlind: bigint;
  bigBlind: bigint;
  holeCards: Record<string, string[]>;
  frame: TableFrame;
};
