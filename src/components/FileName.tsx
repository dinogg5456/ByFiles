import { splitName } from "../lib/paths";

/** Shortens the middle of long names; the full name stays available to assistive tech and as a tooltip. */
export function FileName({ name }: { name: string }) {
  const [start, end] = splitName(name);
  return (
    <span className="file-name" title={name}>
      <span className="file-name-start">{start}</span>
      <span>{end}</span>
    </span>
  );
}
