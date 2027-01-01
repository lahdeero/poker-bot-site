import { formatBigBlinds } from "../hand/timeline";

export function ChipStack({ amount, bigBlind }: { amount: bigint | string; bigBlind: bigint | string }) {
  return (
    <>
      <span className="chip-stack" aria-hidden="true">
        <span className="chip-disc" />
        <span className="chip-disc" />
        <span className="chip-disc" />
        <span className="chip-disc" />
      </span>
      <strong className="chip-amount">{formatBigBlinds(amount, bigBlind)}</strong>
    </>
  );
}
