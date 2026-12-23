// The text of the Word template on a sheet: what changes is marked, and any other text can be selected to mark it.
import { ChevronLeft, ChevronRight } from "lucide-react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { IconButton, Segmented } from "../../components/controls";
import { useT } from "../../i18n";
import { snapSelection, splitParagraph, type Link } from "../../lib/learn";

interface PaperProps {
  paragraphs: string[];
  columns: string[];
  /** Rows with dates and numbers already as they will be written. */
  sample: string[][];
  rows: number;
  links: Link[];
  onLink: (index: number, change: Partial<Link>) => void;
  onAdd: (link: Link) => void;
  onUnlink: (index: number) => void;
}
/** What is being decided: a text just selected, or a mark that was clicked. */
interface Asking { find: string; index: number | null; paragraph: number; start: number }

export function TemplatePaper({ paragraphs, columns, sample, rows, links, onLink, onAdd, onUnlink }: PaperProps) {
  const t = useT();
  const texts = t.learn.fill;
  const [view, setView] = useState<"template" | "filled">("filled");
  const [row, setRow] = useState(0);
  const [asking, setAsking] = useState<Asking | null>(null);
  const paper = useRef<HTMLDivElement>(null);
  const filled = view === "filled" && sample.length > 0;
  const finds = useMemo(() => [...links.map((link) => link.find), ...(asking && asking.index === null ? [asking.find] : [])], [links, asking]);
  const pieces = useMemo(() => paragraphs.map((text) => splitParagraph(text, finds)), [paragraphs, finds]);

  function onSelect() {
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed || selection.rangeCount === 0) return;
    const range = selection.getRangeAt(0);
    const first = segmentAt(range.startContainer);
    if (!first || !paper.current?.contains(range.startContainer)) return;
    const last = segmentAt(range.endContainer);
    const text = paragraphs[first.paragraph];
    const start = first.linked ? first.start : first.start + range.startOffset;
    // A selection that goes on into the next paragraph stops at the end of this one.
    const end = last?.paragraph === first.paragraph ? (last.linked ? last.start + last.length : last.start + range.endOffset) : text.length;
    selection.removeAllRanges();
    const place = snapSelection(text, start, end);
    if (!place) return;
    const find = text.slice(place.start, place.end);
    const known = links.findIndex((link) => link.find === find);
    setAsking({ find, index: known < 0 ? null : known, paragraph: first.paragraph, start: place.start });
  }
  function choose(column: string) {
    if (!asking) return;
    if (asking.index === null) onAdd({ find: asking.find, column, mark: false });
    else onLink(asking.index, { column });
    setAsking(null);
  }
  const askedLink = asking?.index == null ? undefined : links[asking.index];

  return (
    <div className="fill-view">
      <div className="fill-view-bar">
        <Segmented
          label={texts.view}
          value={view}
          choices={[
            { value: "template", label: texts.views.template },
            { value: "filled", label: texts.views.filled },
          ]}
          onChange={setView}
        />
        <span className="spacer" />
        {filled ? (
          <div className="pager">
            <IconButton icon={ChevronLeft} label={texts.previousRow} disabled={row === 0} onClick={() => setRow(row - 1)} />
            <span aria-live="polite">{texts.row(row + 1, rows)}</span>
            <IconButton icon={ChevronRight} label={texts.nextRow} disabled={row >= sample.length - 1} onClick={() => setRow(row + 1)} />
          </div>
        ) : null}
      </div>
      <div className="fill-desk">
        <div ref={paper} className="fill-paper" role="document" aria-label={texts.documentText} onPointerDown={() => setAsking(null)} onPointerUp={() => window.setTimeout(onSelect)}>
          {pieces.map((parts, p) => (
            <p key={p} data-title={p === 0 || undefined}>
              {parts.map((part) => {
                const link = part.link === null ? undefined : links[part.link];
                const at = { "data-paragraph": p, "data-start": part.start, "data-length": part.text.length };
                const isAsked = asking?.paragraph === p && asking.start === part.start;
                if (part.link === null || !link)
                  return (
                    <span key={part.start} {...at} data-asked={isAsked || undefined} className={part.link === null ? undefined : "fill-asked"}>
                      {part.text}
                    </span>
                  );
                const value = link.column ? sample[row]?.[columns.indexOf(link.column)] : undefined;
                const shown = filled && value !== undefined ? value || texts.emptyCell : part.text;
                return (
                  <button
                    key={part.start}
                    type="button"
                    {...at}
                    data-linked
                    data-asked={isAsked || undefined}
                    className="fill-mark"
                    data-state={link.column ? (filled && !value ? "empty" : "on") : link.column === "" ? "off" : "loose"}
                    title={link.column || texts.noColumn}
                    aria-label={`${link.column || texts.noColumn}: ${shown}`}
                    onPointerDown={(event) => event.stopPropagation()}
                    onPointerUp={(event) => event.stopPropagation()}
                    onClick={() => setAsking({ find: link.find, index: part.link, paragraph: p, start: part.start })}
                  >
                    {shown}
                  </button>
                );
              })}
            </p>
          ))}
          {asking ? (
            <ColumnPicker
              key={`${asking.paragraph}|${asking.start}`}
              text={asking.find}
              columns={columns}
              sample={sample[row] ?? []}
              current={askedLink?.column ?? null}
              onChoose={choose}
              extra={askedLink === undefined ? null : askedLink.mark ? { label: texts.leave, onClick: () => choose("") } : { label: texts.unlink(`“${asking.find}”`), onClick: () => { onUnlink(asking.index!); setAsking(null); } }}
              onClose={() => setAsking(null)}
            />
          ) : null}
        </div>
      </div>
      <p className="field-hint fill-note">{rows > sample.length && filled ? texts.onlySample(sample.length) : texts.keepsFormat}</p>
    </div>
  );
}

function segmentAt(node: Node) {
  const element = (node instanceof Element ? node : node.parentElement)?.closest<HTMLElement>("[data-paragraph]");
  if (!element) return null;
  const { paragraph, start, length, linked } = element.dataset;
  return { paragraph: Number(paragraph), start: Number(start), length: Number(length), linked: linked !== undefined };
}

interface PickerProps { text: string; columns: string[]; sample: string[]; current: string | null; onChoose: (column: string) => void; extra: { label: string; onClick: () => void } | null; onClose: () => void }
/** Hangs from the marked text. Arrows, Enter and Escape work as in any menu. */
function ColumnPicker({ text, columns, sample, current, onChoose, extra, onClose }: PickerProps) {
  const t = useT();
  const texts = t.learn.fill;
  const root = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<{ left: number; top: number } | null>(null);
  useLayoutEffect(() => {
    const paper = root.current!.parentElement!;
    const asked = paper.querySelector<HTMLElement>("[data-asked]");
    if (!asked) return;
    const [mark] = asked.getClientRects();
    const box = paper.getBoundingClientRect();
    const desk = paper.parentElement!.getBoundingClientRect();
    const { offsetWidth: width, offsetHeight: height } = root.current!;
    const below = asked.getBoundingClientRect().bottom + 6;
    const fits = below + height <= desk.bottom - 6 || mark.top - height - 6 < desk.top;
    setPlace({ left: Math.max(8, Math.min(mark.left - box.left, box.width - width - 8)), top: (fits ? below : mark.top - height - 6) - box.top });
  }, []);
  useEffect(() => {
    const opener = root.current!.parentElement!.querySelector<HTMLElement>("button[data-asked]");
    const menu = root.current!;
    (menu.querySelector<HTMLElement>("[aria-checked=true]") ?? menu.querySelector<HTMLElement>("button"))?.focus({ preventScroll: true });
    menu.scrollIntoView({ block: "nearest" });
    const outside = (event: PointerEvent) => {
      if (!menu.contains(event.target as Node)) onClose();
    };
    window.addEventListener("pointerdown", outside);
    return () => {
      window.removeEventListener("pointerdown", outside);
      if (opener?.isConnected) opener.focus({ preventScroll: true });
    };
    // Opened once per text: the handlers of the first render are enough.
  }, []);
  function onKeyDown(event: KeyboardEvent) {
    const items = [...root.current!.querySelectorAll<HTMLElement>("button")];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (event.key === "Escape" || event.key === "Tab") onClose();
    else if (event.key === "ArrowDown") items[(at + 1) % items.length].focus();
    else if (event.key === "ArrowUp") items[(at - 1 + items.length) % items.length].focus();
    else return;
    event.preventDefault();
    event.stopPropagation();
  }
  return (
    <div ref={root} className="fill-picker" style={place ?? { left: 0, top: 0, opacity: 0 }} role="menu" aria-label={texts.pick(text)} onKeyDown={onKeyDown} onPointerDown={(event) => event.stopPropagation()} onPointerUp={(event) => event.stopPropagation()}>
      <p>{texts.pick(text)}</p>
      {columns.map((column, i) =>
        column ? (
          <button key={i} type="button" role="menuitemradio" aria-checked={column === current} tabIndex={-1} onClick={() => onChoose(column)}>
            <span>{column}</span>
            <small>{sample[i]}</small>
          </button>
        ) : null,
      )}
      {extra ? (
        <button type="button" role="menuitem" tabIndex={-1} className="fill-picker-extra" onClick={extra.onClick}>
          {extra.label}
        </button>
      ) : null}
    </div>
  );
}
