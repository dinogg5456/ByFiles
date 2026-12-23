// Tools that work on the pages of one PDF.
import { ArrowDownUp, RotateCcw, RotateCw, Scissors, Undo2, X } from "lucide-react";
import { memo, useMemo, useState, type CSSProperties } from "react";
import { Button, Field, IconButton, RadioList, Stepper } from "../../components/controls";
import { pagesProblem } from "../../components/OptionsPanel";
import { PageThumb } from "../../components/PageThumb";
import { moveItem, SortableArea, useSortableItem } from "../../components/Sortable";
import { useT } from "../../i18n";
import type { PdfTool } from "../../lib/api";
import { cutsEvery, formatPages, parseRanges, rangesFromCuts } from "../../lib/pages";
import type { Document } from "./DocumentGate";
import { RunBar } from "./RunBar";

export interface PageToolProps { document: Document; onRun: (tool: PdfTool) => void }

export function ReorderTool({ document, onRun }: PageToolProps) {
  const t = useT();
  const original = useMemo(() => Array.from({ length: document.pages }, (_, i) => i + 1), [document.pages]);
  const [order, setOrder] = useState(original);
  const removed = document.pages - order.length;
  const changed = removed > 0 || order.some((page, i) => page !== i + 1);
  return (
    <>
      <div className="tool-bar">
        <span className="muted">{removed > 0 ? t.pdf.removedPages(removed) : t.pdf.pageCount(document.pages)}</span>
        <span className="spacer" />
        <Button kind="quiet" icon={ArrowDownUp} onClick={() => setOrder(order.toReversed())}>
          {t.pdf.reversePages}
        </Button>
        <Button kind="quiet" icon={Undo2} disabled={!changed} onClick={() => setOrder(original)}>
          {t.pdf.restoreAll}
        </Button>
      </div>
      <div className="tool-scroll">
        <SortableArea ids={order} layout="grid" onMove={(from, to) => setOrder((pages) => moveItem(pages, from, to))}>
          <ol className="pages">
            {order.map((page) => (
              <SortablePage key={page} page={page} document={document} onRemove={order.length > 1 ? setOrder : null} />
            ))}
          </ol>
        </SortableArea>
      </div>
      <RunBar label={t.pdf.action.reorder} problem={changed ? null : t.pdf.unchanged} onRun={() => onRun({ kind: "reorder", order })} />
    </>
  );
}

const SortablePage = memo(function SortablePage({ page, document, onRemove }: { page: number; document: Document; onRemove: ((change: (pages: number[]) => number[]) => void) | null }) {
  const t = useT();
  const { itemRef, itemStyle, handle, isDragging } = useSortableItem(page);
  return (
    <li ref={itemRef} style={itemStyle} className="page" data-lifted={isDragging || undefined}>
      <button type="button" className="page-face page-grab" {...handle} aria-label={t.sort.handle(t.common.page(page))}>
        <PageThumb path={document.path} page={page} ratio={document.ratio} />
      </button>
      <span className="page-number">{page}</span>
      {onRemove ? <IconButton className="page-remove" size={15} icon={X} label={t.pdf.removePage(page)} onClick={() => onRemove((pages) => pages.filter((item) => item !== page))} /> : null}
    </li>
  );
});

export function RotateTool({ document, onRun }: PageToolProps) {
  const t = useT();
  const [picked, setPicked] = useState<ReadonlySet<number>>(new Set());
  const [degrees, setDegrees] = useState(0);
  const turn = (by: number) => setDegrees((value) => (((value + by) % 360) + 360) % 360);
  const toggle = (page: number) =>
    setPicked((current) => {
      const next = new Set(current);
      if (!next.delete(page)) next.add(page);
      return next;
    });
  return (
    <>
      <div className="tool-bar">
        <Button icon={RotateCcw} onClick={() => turn(-90)}>
          {t.pdf.rotateLeft}
        </Button>
        <Button icon={RotateCw} onClick={() => turn(90)}>
          {t.pdf.rotateRight}
        </Button>
        <Button onClick={() => turn(180)}>{t.pdf.rotateHalf}</Button>
        <span className="muted">{picked.size ? t.pdf.rotateSelected(picked.size) : t.pdf.rotateSelect}</span>
        <span className="spacer" />
        {picked.size ? (
          <Button kind="quiet" onClick={() => setPicked(new Set())}>
            {t.pdf.clearSelection}
          </Button>
        ) : null}
      </div>
      <div className="tool-scroll">
        <ol className="pages">
          {Array.from({ length: document.pages }, (_, i) => i + 1).map((page) => (
            <li key={page} className="page">
              <button type="button" className="page-face" aria-pressed={picked.has(page)} aria-label={t.common.page(page)} onClick={() => toggle(page)}>
                <PageThumb path={document.path} page={page} ratio={document.ratio} turn={picked.size === 0 || picked.has(page) ? degrees : 0} />
              </button>
              <span className="page-number">{page}</span>
            </li>
          ))}
        </ol>
      </div>
      <RunBar
        label={t.pdf.action.rotate}
        problem={degrees === 0 ? t.pdf.rotateNone : null}
        onRun={() => onRun({ kind: "rotate", degrees, pages: picked.size === 0 || picked.size === document.pages ? null : formatPages([...picked].sort((a, b) => a - b)) })}
      />
    </>
  );
}

type SplitMode = "each" | "every" | "ranges";
/** Neighbouring files alternate between two tones. */
const PART_TONES = ["var(--ink)", "var(--muted)"];

export function SplitTool({ document, onRun }: PageToolProps) {
  const t = useT();
  const { pages } = document;
  const [mode, setMode] = useState<SplitMode>("ranges");
  const [size, setSize] = useState(2);
  const [text, setText] = useState(() => rangesFromCuts(pages, new Set([Math.ceil(pages / 2)])).join(", "));
  const parsed = useMemo(() => {
    if (mode === "ranges") return parseRanges(text, pages);
    return { ok: true as const, ranges: rangesFromCuts(pages, cutsEvery(pages, mode === "each" ? 1 : size)) };
  }, [mode, text, size, pages]);
  // Which output file each page goes to.
  const parts = useMemo(() => {
    const map = new Map<number, number>();
    if (parsed.ok)
      parsed.ranges.forEach((range, part) => {
        const [from, to = from] = range.split("-").map(Number);
        for (let page = from; page <= to; page++) map.set(page, part);
      });
    return map;
  }, [parsed]);
  const isCut = (page: number) => parts.get(page) !== parts.get(page + 1);

  function toggleCut(page: number) {
    const cuts = new Set<number>();
    for (let i = 1; i < pages; i++) if (isCut(i) !== (i === page)) cuts.add(i);
    setMode("ranges");
    setText(rangesFromCuts(pages, cuts).join(", "));
  }

  return (
    <>
      <div className="tool-split">
        <div className="tool-side">
          <RadioList<SplitMode>
            label={t.pdf.splitMode}
            value={mode}
            choices={[
              { value: "ranges", label: t.pdf.splitRanges },
              { value: "every", label: t.pdf.splitEvery },
              { value: "each", label: t.pdf.splitEach },
            ]}
            onChange={setMode}
          />
          {mode === "ranges" ? (
            <Field label={t.pdf.splitRangesLabel} hint={t.pdf.splitRangesHint} error={parsed.ok ? null : pagesProblem(parsed, t, pages)}>
              {(ids) => <input {...ids} className="input" value={text} onChange={(event) => setText(event.target.value)} />}
            </Field>
          ) : null}
          {mode === "every" ? <Field label={t.pdf.splitEverySize}>{(ids) => <Stepper id={ids.id} label={t.pdf.splitEverySize} value={size} min={1} max={Math.max(1, pages - 1)} onChange={setSize} />}</Field> : null}
        </div>
        <div className="tool-scroll">
          <ol className="pages pages-split">
            {Array.from({ length: pages }, (_, i) => i + 1).map((page) => {
              const part = parts.get(page);
              return (
                <li key={page} className="page" data-left-out={part === undefined || undefined} style={{ "--part": part === undefined ? "transparent" : PART_TONES[part % 2] } as CSSProperties}>
                  <span className="page-face">
                    <PageThumb path={document.path} page={page} ratio={document.ratio} />
                  </span>
                  <span className="page-part">{part === undefined || (page > 1 && !isCut(page - 1)) ? "" : t.pdf.splitPart(part + 1)}</span>
                  <span className="page-number">{page}</span>
                  {page < pages ? (
                    <button type="button" className="cut" aria-pressed={isCut(page)} aria-label={t.pdf.cutAfter(page)} title={t.pdf.cutAfter(page)} onClick={() => toggleCut(page)}>
                      <Scissors size={14} aria-hidden />
                    </button>
                  ) : null}
                </li>
              );
            })}
          </ol>
        </div>
      </div>
      <RunBar
        label={t.pdf.action.split(parsed.ok ? parsed.ranges.length : 0)}
        problem={parsed.ok ? null : pagesProblem(parsed, t, pages)}
        onRun={() => {
          if (parsed.ok) onRun({ kind: "split", ranges: mode === "each" ? [] : parsed.ranges });
        }}
      />
    </>
  );
}
