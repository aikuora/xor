// Xor's mark, drawn small and flat: three plates stacked apart, the middle one, Xor's, in the
// accent. The same object in the bar's corner, a focused moment's header and the map's gate.
import type { ReactElement } from "react";

const plate = (y: number): string => `M12 ${y} L21 ${y + 4.5} L12 ${y + 9} L3 ${y + 4.5} Z`;

export function XorMark({
  className = "size-ui-5",
  title,
}: {
  className?: string;
  title?: string;
}): ReactElement {
  return (
    <svg
      viewBox="0 0 24 24"
      className={`shrink-0 ${className}`}
      role={title ? "img" : undefined}
      aria-label={title}
      aria-hidden={title ? undefined : true}
      fill="none"
      strokeLinejoin="round"
      strokeWidth="1.25"
    >
      <path d={plate(13)} className="stroke-line-dim" />
      <path d={plate(7.5)} className="fill-accent stroke-accent" />
      <path d={plate(2)} className="fill-bg stroke-ink" />
    </svg>
  );
}
