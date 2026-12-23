// Second half of "Documentos a Excel": the table with what was read, and the piece of page behind each value.
import { ArrowLeft, Check, ChevronLeft, ChevronRight, CircleAlert, CircleHelp, ExternalLink, FilePlus, FolderOpen, KeyRound, ListX, PencilLine, RotateCw, Square, X } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Button, IconButton } from "../../components/controls";
import { PasswordDialog } from "../../components/Dialog";
import { FileName } from "../../components/FileName";
import { FormatBadge } from "../../components/FormatBadge";
import { useT } from "../../i18n";
import type { ExtractTemplate, FileInfo } from "../../lib/api";
import { backend } from "../../lib/backend";
import { columnLetter, fieldKey, isPending, looksDifferent, nextPending, parseValue, showValue, toExtractField, unread, type Cell, type CellId, type TaughtField } from "../../lib/learn";
import { fileName } from "../../lib/paths";
import { useStore } from "../../lib/store";
import { rememberPassword } from "../../state/previews";
import { announce, notify, notifyError } from "../../state/ui";
import { OutputMenu } from "../OutputMenu";
import type { Reading, Row, Rows } from "./LearnReading";
import { SaveTableDialog, type SavedTable } from "./LearnSave";
import { saveTemplate, TemplateNameDialog } from "./LearnTemplates";
import { PageSlice } from "./LearnViewable";

interface ReviewProps {
  files: FileInfo[];
  fields: TaughtField[];
  reading: Reading;
  template: ExtractTemplate | undefined;
  onTemplate: (id: string) => void;
  onAdd: () => void;
  onRemove: (paths: string[]) => void;
  /** The document to use as example, if the person was looking at one. */
  onBack: (path: string | null) => void;
}

const FILE_WIDTH = "clamp(200px, 21vw, 290px)";
const WIDTHS = { text: "180px", number: "140px", date: "128px" };

/** A value read with an older version of its field does not count. */
const cellOf = (rows: Rows, path: string, field: TaughtField): Cell | undefined => {
  const cell = rows[path]?.cells[field.id];
  return cell && cell.key === fieldKey(field) ? cell : undefined;
};

export function ReviewStage({ files, fields, reading, template, onTemplate, onAdd, onRemove, onBack }: ReviewProps) {
  const t = useT();
  const texts = t.learn.extract;
  const rows = useStore(reading.store);
  const [active, setActive] = useState<CellId | null>(null);
  const [saving, setSaving] = useState(false);
  const [naming, setNaming] = useState(false);
  const [saved, setSaved] = useState<SavedTable | null>(null);
  // Fixed widths: the columns do not jump while the values arrive.
  const widths = [FILE_WIDTH, ...fields.map((item) => WIDTHS[item.kind])];
  const table = useRef<HTMLTableElement>(null);
  const input = useRef<HTMLInputElement>(null);

  const paths = useMemo(() => files.map((file) => file.path), [files]);
  const ids = useMemo(() => fields.map((field) => field.id), [fields]);
  const byId = useMemo(() => new Map(fields.map((field) => [field.id, field])), [fields]);
  const lookup = (id: CellId) => cellOf(rows, id.path, byId.get(id.field)!);

  // New documents are read on their own. Stopped and failed ones wait for the person.
  useEffect(() => {
    const now = reading.store.get();
    const fresh = paths.filter((path) => now[path] === undefined || (now[path].state === "done" && unread(now[path].cells, fields).length > 0));
    if (fresh.length > 0) reading.read(fresh, fields);
  }, [paths, fields, reading]);

  const states = paths.map((path) => rows[path]?.state ?? "waiting");
  const busy = states.filter((state) => state === "waiting" || state === "reading").length;
  const done = states.filter((state) => state === "done").length;
  const stopped = paths.filter((_, i) => states[i] === "stopped");
  const pending = paths.reduce((sum, path) => sum + (rows[path]?.state === "done" ? fields.filter((field) => isPending(cellOf(rows, path, field))).length : 0), 0);

  const alive = active !== null && byId.has(active.field) && paths.includes(active.path);
  const first = nextPending(paths, ids, lookup, null);
  // The first doubt is on screen without asking, and stays there while others arrive.
  if (!alive && first) setActive(first);
  else if (active && !alive) setActive(null);
  const cell = alive ? lookup(active) : undefined;
  const file = alive ? files.find((item) => item.path === active.path) : undefined;
  const field = alive ? byId.get(active.field) : undefined;

  useEffect(() => {
    if (alive) table.current?.querySelector("[data-active]")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [alive]);

  const wasBusy = useRef(false);
  useEffect(() => {
    if (wasBusy.current && busy === 0) announce(`${texts.readCount(done)}. ${pending ? texts.pending(pending) : texts.allReviewed}`);
    wasBusy.current = busy > 0;
  }, [busy, done, pending, texts]);

  const select = useCallback((id: CellId, focus = false) => {
    setActive(id);
    requestAnimationFrame(() => {
      const element = table.current?.querySelector<HTMLElement>("[data-active]");
      element?.scrollIntoView({ block: "nearest", inline: "nearest" });
      if (focus) element?.focus({ preventScroll: true });
    });
  }, []);
  function jump(step: 1 | -1) {
    const next = nextPending(paths, ids, lookup, active, step);
    if (next) select(next);
  }
  function settle(change?: Pick<Cell, "value" | "text">) {
    if (!active) return;
    reading.review(active.path, active.field, change);
    // The list is about to change: looks for the next one without this one.
    const next = nextPending(paths, ids, (id) => (id.path === active.path && id.field === active.field ? undefined : lookup(id)), active);
    if (next) select(next);
    else table.current?.querySelector<HTMLElement>("[data-active]")?.focus();
  }

  function onKeyDown(event: KeyboardEvent) {
    if (!active || !(event.target as HTMLElement).matches("[data-cell]")) return;
    const [row, column] = [paths.indexOf(active.path), ids.indexOf(active.field)];
    const move = (r: number, c: number) => {
      event.preventDefault();
      select({ path: paths[Math.min(Math.max(r, 0), paths.length - 1)], field: ids[Math.min(Math.max(c, 0), ids.length - 1)] }, true);
    };
    if (event.key === "ArrowDown") move(row + 1, column);
    else if (event.key === "ArrowUp") move(row - 1, column);
    else if (event.key === "ArrowLeft") move(row, column - 1);
    else if (event.key === "ArrowRight") move(row, column + 1);
    else if (event.key === "Home") move(event.ctrlKey ? 0 : row, 0);
    else if (event.key === "End") move(event.ctrlKey ? paths.length - 1 : row, ids.length - 1);
    else if (event.key === "PageDown") move(row + 8, column);
    else if (event.key === "PageUp") move(row - 8, column);
    else if (event.key === "Enter" || event.key === "F2" || (event.key.length === 1 && event.key !== " " && !event.ctrlKey && !event.altKey)) {
      // Typing over a cell replaces it, as in Excel.
      if (event.key === "Enter" || event.key === "F2") event.preventDefault();
      input.current?.focus();
      input.current?.select();
    }
  }

  const unlock = useCallback(
    (path: string, password: string) => {
      rememberPassword(path, password);
      reading.read([path], fields);
    },
    [reading, fields],
  );
  const retry = useCallback((path: string) => reading.read([path], fields), [reading, fields]);
  const removeOne = useCallback((path: string) => onRemove([path]), [onRemove]);

  return (
    <>
      <div className="tool-bar learn-review-bar">
        <Button icon={ArrowLeft} onClick={() => onBack(active?.path ?? null)}>
          {texts.back}
        </Button>
        <Button icon={FilePlus} onClick={onAdd}>
          {texts.add}
        </Button>
        <span className="spacer" />
        <span className="learn-counts">
          {busy > 0 ? (
            <>
              <span className="learn-track" role="progressbar" aria-label={texts.progress(files.length - busy, files.length)} aria-valuemin={0} aria-valuemax={files.length} aria-valuenow={files.length - busy}>
                <span style={{ transform: `scaleX(${(files.length - busy) / files.length})` }} />
              </span>
              <span>{texts.progress(files.length - busy, files.length)}</span>
            </>
          ) : (
            <span>{stopped.length > 0 ? texts.unreadCount(stopped.length) : texts.readCount(done)}</span>
          )}
          {pending > 0 ? (
            <strong>
              <CircleHelp size={15} aria-hidden />
              {texts.pending(pending)}
            </strong>
          ) : busy === 0 && done > 0 ? (
            <strong className="learn-ok">
              <Check size={15} strokeWidth={2.6} aria-hidden />
              {texts.allReviewed}
            </strong>
          ) : null}
        </span>
        {busy > 0 ? (
          <Button kind="quiet" icon={Square} onClick={reading.stop}>
            {texts.stop}
          </Button>
        ) : stopped.length > 0 ? (
          <Button icon={RotateCw} onClick={() => reading.read(stopped, fields)}>
            {texts.resume}
          </Button>
        ) : null}
        <IconButton icon={ListX} label={texts.clearFiles} onClick={() => onRemove(paths)} />
      </div>

      <Lens ref={input} file={file} field={field} cell={cell} waiting={busy > 0} others={pending - (isPending(cell) ? 1 : 0)} onSettle={settle} onJump={jump} />

      <div className="learn-table-wrap">
        <table ref={table} className="learn-table" role="grid" aria-label={texts.table} style={{ minWidth: `calc(${widths.join(" + ")})` }} onKeyDown={onKeyDown}>
          <colgroup>
            {widths.map((width, i) => (
              <col key={i} style={{ width }} />
            ))}
          </colgroup>
          <thead>
            <tr>
              <th scope="col">{texts.file}</th>
              {fields.map((item, i) => (
                <th key={item.id} scope="col" data-kind={item.kind} data-here={item.id === active?.field || undefined}>
                  <span>
                    <b aria-hidden>{columnLetter(i)}</b>
                    <span title={item.name}>{item.name}</span>
                  </span>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {files.map((item, i) => (
              <DocumentRow
                key={item.path}
                file={item}
                fields={fields}
                row={rows[item.path]}
                active={active?.path === item.path ? active.field : null}
                entry={!alive && i === 0}
                onSelect={select}
                onUnlock={unlock}
                onRetry={retry}
                onRemove={removeOne}
              />
            ))}
          </tbody>
        </table>
      </div>

      {saved ? (
        <SavedBar saved={saved} canTeach={template === undefined} onKeep={() => setNaming(true)} onClose={() => setSaved(null)} />
      ) : null}
      <footer className="action-bar">
        <OutputMenu />
        <span className="spacer" />
        <span className="muted run-note">{done === 0 && busy === 0 ? texts.needRow : null}</span>
        <Button kind="main" className="btn-big" disabled={done === 0 || busy > 0} onClick={() => setSaving(true)}>
          {texts.save}
        </Button>
      </footer>
      {saving ? (
        <SaveTableDialog
          files={files.filter((item) => rows[item.path]?.state === "done")}
          skipped={files.length - done}
          fields={fields}
          valueOf={(path, item) => cellOf(rows, path, item)?.value ?? ""}
          pending={pending}
          name={template?.name}
          onClose={() => setSaving(false)}
          onReview={() => {
            setSaving(false);
            if (first) select(first, true);
          }}
          onSaved={setSaved}
        />
      ) : null}
      {naming ? (
        <TemplateNameDialog
          title={texts.saveTemplate}
          body={texts.saveTemplateBody}
          initial=""
          onClose={() => setNaming(false)}
          onSave={async (name) => {
            const id = crypto.randomUUID();
            if (!(await saveTemplate({ id, name, fields: fields.map(toExtractField) }))) return false;
            onTemplate(id);
            notify(texts.templateSaved(name));
            return true;
          }}
        />
      ) : null}
    </>
  );
}

interface DocumentRowProps {
  file: FileInfo;
  fields: TaughtField[];
  row: Row | undefined;
  active: string | null;
  /** The table is one stop for the Tab key; this row has it when nothing is chosen. */
  entry: boolean;
  onSelect: (id: CellId) => void;
  onUnlock: (path: string, password: string) => void;
  onRetry: (path: string) => void;
  onRemove: (path: string) => void;
}
const DocumentRow = memo(function DocumentRow({ file, fields, row, active, entry, onSelect, onUnlock, onRetry, onRemove }: DocumentRowProps) {
  const t = useT();
  const texts = t.learn.extract;
  const [asking, setAsking] = useState(false);
  const state = row?.state ?? "waiting";
  const different = state === "done" && row !== undefined && looksDifferent(row.cells, fields);
  return (
    <tr data-state={state}>
      <th scope="row">
        <div className="learn-file">
          <FormatBadge format={file.format!} size="s" />
          <span className="learn-file-name">
            <FileName name={file.name} />
            {different ? <small title={texts.otherDesignHint}>{texts.otherDesign}</small> : null}
          </span>
          <IconButton icon={X} size={14} label={`${t.common.remove}: ${file.name}`} onClick={() => onRemove(file.path)} />
        </div>
      </th>
      {state === "failed" ? (
        <td colSpan={fields.length} className="learn-failed">
          <div>
            <CircleAlert size={15} aria-hidden />
            <span title={row?.error?.detail || undefined}>{t.errors.title[row?.error?.code ?? "failed"]}</span>
            {row?.error?.code === "password" ? (
              <Button icon={KeyRound} onClick={() => setAsking(true)}>
                {t.jobs.enterPassword}
              </Button>
            ) : (
              <Button kind="quiet" icon={RotateCw} onClick={() => onRetry(file.path)}>
                {t.common.retry}
              </Button>
            )}
          </div>
          {asking ? (
            <PasswordDialog
              name={file.name}
              onClose={() => setAsking(false)}
              onSubmit={(password) => {
                setAsking(false);
                onUnlock(file.path, password);
              }}
            />
          ) : null}
        </td>
      ) : state !== "done" ? (
        <td colSpan={fields.length} className="learn-waiting">
          <span>{texts.row[state]}</span>
        </td>
      ) : (
        fields.map((field, i) => {
          const cell = row?.cells[field.id];
          const mark = !cell ? null : isPending(cell) ? cell.certainty : cell.edited ? "edited" : cell.reviewed ? "reviewed" : null;
          const text = cell ? showValue(field.kind, cell.value, t.locale) : "";
          const isActive = active === field.id;
          return (
            <td key={field.id} data-kind={field.kind} role="gridcell" aria-selected={isActive}>
              <button
                type="button"
                data-cell
                data-active={isActive || undefined}
                data-mark={mark ?? undefined}
                tabIndex={isActive || (entry && i === 0) ? 0 : -1}
                title={text || undefined}
                aria-label={[`${field.name}: ${text || texts.cell.empty}`, mark && texts.cell[mark as keyof typeof texts.cell]].filter(Boolean).join(", ")}
                onClick={() => onSelect({ path: file.path, field: field.id })}
                onFocus={() => {
                  if (!isActive) onSelect({ path: file.path, field: field.id });
                }}
              >
                {mark === "doubt" ? <CircleHelp size={15} aria-hidden /> : mark === "missing" ? <CircleAlert size={15} aria-hidden /> : mark === "edited" ? <PencilLine size={13} aria-hidden /> : mark === "reviewed" ? <Check size={14} aria-hidden /> : null}
                <span>{text || (mark === "missing" ? texts.missing : "")}</span>
              </button>
            </td>
          );
        })
      )}
    </tr>
  );
});

interface LensProps {
  ref: React.Ref<HTMLInputElement>;
  file: FileInfo | undefined;
  field: TaughtField | undefined;
  cell: Cell | undefined;
  waiting: boolean;
  /** Doubtful values besides this one. */
  others: number;
  onSettle: (change?: Pick<Cell, "value" | "text">) => void;
  onJump: (step: 1 | -1) => void;
}
/** The formula bar of this table: where the value was printed, and the value. Enter accepts it and goes on. */
function Lens({ ref, file, field, cell, waiting, others, onSettle, onJump }: LensProps) {
  const t = useT();
  const texts = t.learn.extract;
  const [draft, setDraft] = useState<{ id: string; text: string } | null>(null);
  if (!file || !field)
    return (
      <section className="lens lens-empty" aria-label={texts.lens}>
        <p>{waiting ? texts.lensWaiting : texts.lensNone}</p>
      </section>
    );
  const id = `${file.path}|${field.id}`;
  const shown = cell ? showValue(field.kind, cell.value, t.locale) : "";
  const text = draft?.id === id ? draft.text : shown;
  const changed = text.trim() !== shown;
  const parsed = parseValue(field.kind, text, t.locale);
  const pending = isPending(cell);
  const why = !cell ? "" : pending || !cell.reviewed ? texts.why[cell.certainty] : cell.edited ? texts.why.edited : texts.why.reviewed;
  const wrong = parsed === null && (changed || cell?.edited);
  function commit() {
    if (!cell) return;
    setDraft(null);
    onSettle(changed ? { value: parsed ?? text.trim(), text: text.trim() } : undefined);
  }
  return (
    <section className="lens" aria-label={texts.lens}>
      <PageSlice key={id} path={file.path} area={cell?.area ?? field.area} found={Boolean(cell?.area)} name={field.name} />
      <form
        className="lens-side"
        onSubmit={(event) => {
          event.preventDefault();
          commit();
        }}
      >
        <label className="lens-label" htmlFor="learn-lens">
          <strong>{field.name}</strong>
          <FileName name={file.name} />
        </label>
        <div className="lens-row">
          <input
            ref={ref}
            id="learn-lens"
            className="input"
            data-kind={field.kind}
            value={text}
            disabled={!cell}
            autoComplete="off"
            spellCheck={false}
            aria-describedby="learn-lens-why"
            onChange={(event) => setDraft({ id, text: event.target.value })}
            onKeyDown={(event) => {
              if (event.key === "Escape") setDraft(null);
            }}
          />
          <Button kind="main" type="submit" disabled={!cell || (!pending && !changed)}>
            {changed ? texts.change : cell?.certainty === "missing" && text === "" ? texts.leaveEmpty : texts.accept}
          </Button>
          <IconButton icon={ChevronLeft} label={texts.previous} disabled={others < 1} onClick={() => onJump(-1)} />
          <IconButton icon={ChevronRight} label={texts.next} disabled={others < 1} onClick={() => onJump(1)} />
        </div>
        <p id="learn-lens-why" className="lens-why" data-pending={pending || undefined} role="status">
          {wrong ? texts.wrongKind[field.kind] : why}
        </p>
      </form>
    </section>
  );
}

function SavedBar({ saved, canTeach, onKeep, onClose }: { saved: SavedTable; canTeach: boolean; onKeep: () => void; onClose: () => void }) {
  const t = useT();
  const texts = t.learn.extract;
  const run = (promise: Promise<void>) => void promise.catch(notifyError);
  return (
    <div className="learn-done" role="status">
      <FormatBadge format="xlsx" size="s" />
      <span className="learn-done-name">
        <FileName name={fileName(saved.path)} />
      </span>
      <span className="muted">{texts.savedAs(saved.rows)}</span>
      <span className="spacer" />
      {canTeach ? (
        <Button kind="quiet" onClick={onKeep} title={texts.again}>
          {texts.saveTemplate}
        </Button>
      ) : null}
      <Button icon={ExternalLink} onClick={() => run(backend.openPath(saved.path))}>
        {t.preview.show}
      </Button>
      <IconButton icon={FolderOpen} label={t.jobs.reveal} onClick={() => run(backend.revealPath(saved.path))} />
      <IconButton icon={X} label={t.common.close} onClick={onClose} />
    </div>
  );
}
