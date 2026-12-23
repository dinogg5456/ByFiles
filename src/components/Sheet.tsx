import { useState, type CSSProperties, type ReactNode } from "react";
import { formatLook } from "../lib/formats";
import { useCatalog } from "../state/app";
import { useT } from "../i18n";
import { formatLabel } from "../lib/display";
import { SheetArt } from "./SheetArt";

interface SheetProps {
  side: "from" | "to";
  format: string;
  /** Line at the top of the sheet. */
  note: ReactNode;
  /** 0-1 while converting: the sheet gets inked as files finish. */
  progress?: number;
  onClick?: () => void;
  clickLabel?: string;
}

export function Sheet({ side, format, note, progress, onClick, clickLabel }: SheetProps) {
  const t = useT();
  const catalog = useCatalog();
  const look = formatLook(format, catalog.formats.get(format)?.family);
  const [shown, setShown] = useState({ color: look.color, under: look.color });
  // The previous colour stays underneath while the new sheet slides over it.
  if (shown.color !== look.color) setShown({ color: look.color, under: shown.color });
  const label = formatLabel(format, catalog, t);
  const word = side === "from" ? t.convert.from : t.convert.to;
  const Tag = onClick ? "button" : "div";
  return (
    <Tag
      type={onClick ? "button" : undefined}
      onClick={onClick}
      aria-label={clickLabel ? `${word} ${label}. ${clickLabel}` : undefined}
      title={clickLabel}
      className={`sheet sheet-${side}`}
      style={{ "--c": look.color, "--on": look.ink, "--under": shown.under, "--len": word.length + 1 + label.length } as CSSProperties}
    >
      <span className="sheet-paper">
        <span key={format} className="sheet-face">
          <SheetArt art={look.art} />
          {progress === undefined ? null : <span className="sheet-uninked" style={{ transform: `scaleX(${1 - progress})` }} />}
          <span className="sheet-note">{note}</span>
          <span className="sheet-words">
            <span className="sheet-prep">{word} </span>
            {label}
          </span>
        </span>
        <span className="sheet-fold" />
      </span>
    </Tag>
  );
}
