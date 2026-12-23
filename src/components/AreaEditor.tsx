import { ChevronLeft, ChevronRight } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import { useT } from "../i18n";
import type { Area } from "../lib/api";
import { boxBetween, countByPage, moveBox, resizeBox, type Box, type BoxRules, type Handle } from "../lib/areas";
import { usePreview } from "../state/previews";
import { IconButton } from "./controls";
import { ErrorText } from "./ErrorText";

const PAGE_WIDTH = 1100;
const STEP = 0.01;
const CORNERS: Handle[] = [{ x: -1, y: -1 }, { x: 1, y: -1 }, { x: -1, y: 1 }, { x: 1, y: 1 }];
const EDGES: Handle[] = [{ x: 0, y: -1 }, { x: 1, y: 0 }, { x: 0, y: 1 }, { x: -1, y: 0 }];
const KEYS: Record<string, [x: number, y: number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

type Gesture =
  | { kind: "draw"; x: number; y: number }
  | { kind: "move"; x: number; y: number; index: number; box: Box }
  | { kind: "resize"; x: number; y: number; index: number; box: Box; handle: Handle };

export interface AreaEditorProps {
  document: { path: string; pages: number; ratio: number };
  page: number;
  onPage: (page: number) => void;
  /** Areas of every page; only the current page's are shown. */
  areas: readonly Area[];
  selected: number | null;
  onSelect: (index: number | null) => void;
  onChange: (index: number, area: Area) => void;
  onRemove?: (index: number) => void;
  /** Lets the pointer draw new boxes on the page. */
  onDraw?: (box: Box) => void;
  rules: BoxRules;
  /** width / height of what goes in the areas, when it must keep its shape. */
  pictureRatio?: number;
  label: (index: number) => string;
  /** Class of each area, and what goes inside. */
  areaClass: string;
  children?: ReactNode;
  /** Painted between the page and the areas. */
  backdrop?: ReactNode;
}

/** One page of the PDF with boxes on it that can be drawn, moved and resized. Shared by sign, redact and crop. */
export function AreaEditor({ document, page, onPage, areas, selected, onSelect, onChange, onRemove, onDraw, rules, pictureRatio, label, areaClass, children, backdrop }: AreaEditorProps) {
  const t = useT();
  const preview = usePreview(document.path, page, PAGE_WIDTH);
  const pageRef = useRef<HTMLDivElement>(null);
  const gesture = useRef<Gesture | null>(null);
  const [draft, setDraft] = useState<Box | null>(null);
  const ratio = preview.state === "ready" ? preview.preview.width / preview.preview.height : document.ratio;
  const limits: BoxRules = pictureRatio === undefined ? rules : { ...rules, aspect: pictureRatio / ratio };
  const handles = pictureRatio === undefined ? [...CORNERS, ...EDGES] : CORNERS;

  // A new box takes the focus, ready for the arrow keys.
  const count = areas.length;
  const lastCount = useRef(count);
  useEffect(() => {
    if (count > lastCount.current) pageRef.current?.querySelector<HTMLElement>("[data-selected]")?.focus({ preventScroll: true });
    lastCount.current = count;
  }, [count]);

  function at(event: PointerEvent): [x: number, y: number] {
    const { left, top, width, height } = pageRef.current!.getBoundingClientRect();
    return [(event.clientX - left) / width, (event.clientY - top) / height];
  }
  function onPointerDown(event: PointerEvent<HTMLDivElement>) {
    if (event.button !== 0) return;
    const [x, y] = at(event);
    const target = event.target as HTMLElement;
    const element = target.closest<HTMLElement>("[data-area]");
    if (element) {
      const index = Number(element.dataset.area);
      const handle = target.dataset.handle?.split(",").map(Number);
      const start = { x, y, index, box: areas[index] };
      gesture.current = handle ? { ...start, kind: "resize", handle: { x: handle[0], y: handle[1] } as Handle } : { ...start, kind: "move" };
      onSelect(index);
      element.focus({ preventScroll: true });
    } else {
      onSelect(null);
      if (!onDraw) return;
      gesture.current = { kind: "draw", x, y };
    }
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
  }
  function onPointerMove(event: PointerEvent) {
    const now = gesture.current;
    if (!now) return;
    const [x, y] = at(event);
    if (now.kind === "draw") return setDraft(boxBetween(now.x, now.y, x, y));
    const change = now.kind === "move" ? moveBox(now.box, x - now.x, y - now.y, limits) : resizeBox(now.box, now.handle, x - now.x, y - now.y, limits);
    onChange(now.index, { ...areas[now.index], ...change });
  }
  function end(finished: boolean) {
    // A click without dragging is not a box.
    if (finished && draft && draft.width >= limits.min && draft.height >= limits.min) onDraw?.(draft);
    gesture.current = null;
    setDraft(null);
  }
  function onKeyDown(event: KeyboardEvent, index: number) {
    const key = KEYS[event.key];
    if (event.ctrlKey || event.altKey) return;
    if (key) {
      const [dx, dy] = [key[0] * STEP, key[1] * STEP];
      onChange(index, event.shiftKey ? resizeBox(areas[index], { x: key[0] ? 1 : 0, y: key[1] ? 1 : 0 }, dx, dy, limits) : moveBox(areas[index], dx, dy, limits));
    } else if ((event.key === "Delete" || event.key === "Backspace") && onRemove) {
      onRemove(index);
      pageRef.current?.focus({ preventScroll: true });
    } else return;
    event.preventDefault();
  }

  return (
    <div className="area-editor">
      <div className="area-stage">
        {preview.state === "failed" ? (
          <ErrorText error={preview.error} />
        ) : (
          <div
            ref={pageRef}
            className="area-page"
            data-draws={onDraw ? true : undefined}
            tabIndex={-1}
            style={{ "--ratio": ratio } as CSSProperties}
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={() => end(true)}
            onPointerCancel={() => end(false)}
          >
            {preview.state === "ready" ? <img src={preview.preview.dataUrl} alt={t.common.pageOf(page, document.pages)} draggable={false} /> : null}
            {backdrop}
            {areas.map((area, index) =>
              area.page === page ? (
                <div
                  key={index}
                  data-area={index}
                  role="button"
                  tabIndex={0}
                  className={`area ${areaClass}`}
                  data-selected={index === selected || undefined}
                  aria-label={label(index)}
                  aria-describedby="area-keys"
                  style={place(area)}
                  onFocus={() => onSelect(index)}
                  onKeyDown={(event) => onKeyDown(event, index)}
                >
                  {children}
                  {index === selected ? handles.map(({ x, y }) => <span key={`${x},${y}`} className="area-handle" data-handle={`${x},${y}`} style={{ left: `${(x + 1) * 50}%`, top: `${(y + 1) * 50}%` }} />) : null}
                </div>
              ) : null,
            )}
            {draft ? <div className={`area ${areaClass}`} style={place(draft)} /> : null}
          </div>
        )}
      </div>
      <div className="area-foot">
        <p id="area-keys" className="field-hint">
          {onRemove ? t.area.keysRemove : t.area.keys}
        </p>
        {document.pages > 1 ? (
          <nav className="pager" aria-label={t.area.pages}>
            <IconButton icon={ChevronLeft} label={t.common.previousPage} disabled={page === 1} onClick={() => onPage(page - 1)} />
            <PageField page={page} pages={document.pages} onPage={onPage} />
            <IconButton icon={ChevronRight} label={t.common.nextPage} disabled={page === document.pages} onClick={() => onPage(page + 1)} />
          </nav>
        ) : null}
      </div>
    </div>
  );
}

function PageField({ page, pages, onPage }: { page: number; pages: number; onPage: (page: number) => void }) {
  const t = useT();
  const [typed, setTyped] = useState<string | null>(null);
  return (
    <label className="page-field">
      <input
        className="input"
        inputMode="numeric"
        aria-label={t.common.pageOf(page, pages)}
        value={typed ?? page}
        onFocus={(event) => event.target.select()}
        onBlur={() => setTyped(null)}
        onChange={(event) => {
          const text = event.target.value.replace(/\D/g, "");
          setTyped(text);
          const next = Number(text);
          if (next >= 1 && next <= pages) onPage(next);
        }}
      />
      / {pages}
    </label>
  );
}

/** Shortcuts to the pages that have areas. */
export function AreaPages({ areas, page, onPage }: { areas: readonly Area[]; page: number; onPage: (page: number) => void }) {
  const t = useT();
  return (
    <ul className="area-pages">
      {countByPage(areas).map(([number, count]) => (
        <li key={number}>
          <button type="button" aria-current={number === page || undefined} aria-label={t.area.goTo(number, count)} title={t.area.goTo(number, count)} onClick={() => onPage(number)}>
            {number}
            {count > 1 ? <small>× {count}</small> : null}
          </button>
        </li>
      ))}
    </ul>
  );
}

function place({ x, y, width, height }: Box): CSSProperties {
  const percent = (value: number) => `${value * 100}%`;
  return { left: percent(x), top: percent(y), width: percent(width), height: percent(height) };
}
