import type { ReactNode } from "react";
import logoUrl from "../assets/bylabs-logo.svg";
import { BLADE_BOX, LOWER_BLADE, MARK_BOX, UPPER_BLADE } from "../lib/mark";

export function Mark({ size }: { size: number }) {
  return (
    <svg viewBox={MARK_BOX} height={size} width={size} fill="currentColor" aria-hidden data-tauri-drag-region>
      <path d={UPPER_BLADE} />
      <path d={LOWER_BLADE} />
    </svg>
  );
}

/** Symbol and wordmark, in the colour of the text around it. */
export function Logo() {
  return <span role="img" aria-label="ByLabs" className="logo" style={{ maskImage: `url("${logoUrl}")` }} />;
}

/** One blade of the symbol, used where something is cut, moved forward or finished. */
export function Blade({ progress, children }: { /** 0-1, fills it from the left. */ progress?: number; children?: ReactNode }) {
  return (
    <span className="blade">
      <svg viewBox={BLADE_BOX} aria-hidden>
        <path className="blade-edge" d={LOWER_BLADE} />
        <path className="blade-body" d={LOWER_BLADE} />
        {progress === undefined ? null : <path className="blade-fill" d={LOWER_BLADE} style={{ clipPath: `inset(0 ${(1 - progress) * 100}% 0 0)` }} />}
      </svg>
      {children}
    </span>
  );
}
