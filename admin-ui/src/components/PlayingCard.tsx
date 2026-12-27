const RANK_LABELS: Record<string, string> = {
  "2": "Two",
  "3": "Three",
  "4": "Four",
  "5": "Five",
  "6": "Six",
  "7": "Seven",
  "8": "Eight",
  "9": "Nine",
  T: "Ten",
  J: "Jack",
  Q: "Queen",
  K: "King",
  A: "Ace",
};

const RANK_DISPLAY: Record<string, string> = { T: "10" };
const SUITS: Record<string, { symbol: string; name: string; color: "red" | "blue" | "green" | "black" }> = {
  h: { symbol: "♥", name: "hearts", color: "red" },
  d: { symbol: "♦", name: "diamonds", color: "blue" },
  c: { symbol: "♣", name: "clubs", color: "green" },
  s: { symbol: "♠", name: "spades", color: "black" },
};

export function cardAccessibleLabel(code: string): string {
  const suit = SUITS[code.slice(-1)];
  const rank = code.slice(0, -1);
  if (!suit || !rank) return code;
  return `${RANK_LABELS[rank] ?? rank} of ${suit.name}`;
}

export function PlayingCard({ card, empty = false, faceDown = false, size = "md" }: { card?: string; empty?: boolean; faceDown?: boolean; size?: "sm" | "md" | "lg" }) {
  if (faceDown) {
    return <span className={`playing-card card-back card-${size}`} role="img" aria-label="Face-down card" />;
  }
  if (empty || !card) {
    return <span className={`playing-card card-empty card-${size}`} aria-hidden="true" />;
  }
  const suitCode = card.slice(-1);
  const suit = SUITS[suitCode] ?? { symbol: "?", name: "unknown", color: "black" as const };
  const rankCode = card.slice(0, -1);
  const rank = RANK_DISPLAY[rankCode] ?? rankCode;
  return (
    <span
      className={`playing-card card-${size} suit-${suitCode} card-${suit.color}`}
      role="img"
      aria-label={cardAccessibleLabel(card)}
    >
      <span className="card-rank">{rank}</span>
      <span className="card-suit" aria-hidden="true">{suit.symbol}</span>
    </span>
  );
}
