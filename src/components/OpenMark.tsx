import type { CSSProperties } from "react";
import { useT } from "../i18n";
import { formatLabel } from "../lib/display";
import { formatLook } from "../lib/formats";
import { LOWER_BLADE, MARK_BOX, UPPER_BLADE } from "../lib/mark";
import { useCatalog } from "../state/app";
import { SheetArt } from "./SheetArt";

const FILES = ["mp3", "xlsx", "jpg", "docx", "pdf"];

/** The ByLabs symbol opened along its own cut, with files passing between the blades. It opens wider to receive a drop. */
export function OpenMark() {
  const t = useT();
  const catalog = useCatalog();
  return (
    <div className="open-mark" aria-hidden>
      <div className="open-mark-board">
        <svg className="open-mark-upper" viewBox={MARK_BOX}>
          <path d={UPPER_BLADE} />
        </svg>
        <div className="open-mark-files">
          {FILES.map((id, i) => {
            const look = formatLook(id);
            return (
              <span key={id} className="open-mark-sheet" style={{ "--c": look.color, "--on": look.ink, "--i": i } as CSSProperties}>
                <span className="fan-paper">
                  <SheetArt art={look.art} />
                  <b>{formatLabel(id, catalog, t)}</b>
                  <span className="sheet-fold" />
                </span>
              </span>
            );
          })}
        </div>
        <svg className="open-mark-lower" viewBox={MARK_BOX}>
          <path d={LOWER_BLADE} />
        </svg>
      </div>
    </div>
  );
}
