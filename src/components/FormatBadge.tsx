import { memo, type CSSProperties } from "react";
import { badgeText } from "../lib/display";
import { formatLook } from "../lib/formats";
import { useCatalog } from "../state/app";

/** A tiny sheet in the format's colour: the same object as the big sheets, everywhere else in the app. */
export const FormatBadge = memo(function FormatBadge({ format, size = "m" }: { format: string; size?: "s" | "m" | "l" }) {
  const info = useCatalog().formats.get(format);
  const look = formatLook(format, info?.family);
  const text = badgeText(info, format);
  return (
    <span className={`badge badge-${size}`} data-long={text.length > 3 || undefined} style={{ "--c": look.color, "--on": look.ink } as CSSProperties} aria-hidden>
      {text}
    </span>
  );
});
