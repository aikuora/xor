// The server's log: one JSON line per event, made only of the fields each caller names, so no
// header, query, body, token or secret reaches it.

/** A line of the log: a few named values, never a request's contents. */
export type Line = Readonly<Record<string, string | number>>;

export type Log = (line: Line) => void;

/** A log that writes each line, with its time, to `out`. */
export function logTo(
  out: { write(text: string): unknown },
  now: () => Date = () => new Date(),
): Log {
  return (line) => {
    out.write(`${JSON.stringify({ at: now().toISOString(), ...line })}\n`);
  };
}
