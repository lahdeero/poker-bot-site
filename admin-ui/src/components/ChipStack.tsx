export function ChipStack({ amount }: { amount: bigint | string }) {
  return (
    <>
      <span className="chip-stack" aria-hidden="true">
        <span className="chip-disc" />
        <span className="chip-disc" />
        <span className="chip-disc" />
        <span className="chip-disc" />
      </span>
      <strong className="chip-amount">{amount.toString()}</strong>
    </>
  );
}
