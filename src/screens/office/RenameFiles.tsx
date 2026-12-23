import { ArrowRight, CircleAlert, FilePlus, KeyRound, ListX, RotateCcw, RotateCw, Square, Undo2, X } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Button, IconButton } from "../../components/controls";
import { PasswordDialog } from "../../components/Dialog";
import { DropZone } from "../../components/DropZone";
import { FileName } from "../../components/FileName";
import { FormatBadge } from "../../components/FormatBadge";
import { useT } from "../../i18n";
import type { ApiError, FileInfo, FormatInfo, NameFacts } from "../../lib/api";
import { backend, toApiError } from "../../lib/backend";
import { planNames, proposeName, splitExtension, type NamePart, type NameRow, type PlannedName } from "../../lib/learn";
import { fileName, parentFolder } from "../../lib/paths";
import { passwordFor, rememberPassword } from "../../state/previews";
import { announce, notifyError } from "../../state/ui";
import { useDocuments } from "./LearnFiles";
import { NamePattern } from "./LearnPattern";
import { createLanes } from "./LearnReading";

const FAMILIES = ["document", "sheet", "slides", "image"];
const NOT_DOCUMENTS = ["svg", "ico", "gif", "json", "xml", "yaml"];
const readable = (format: FormatInfo) => FAMILIES.includes(format.family) && !NOT_DOCUMENTS.includes(format.id);

interface Entry {
  state: "waiting" | "reading" | "done" | "failed" | "stopped";
  facts: NameFacts | null;
  error: ApiError | null;
  /** Name typed by the person. */
  typed: string | null;
  /** null lets ByFiles decide by how much it knows. */
  include: boolean | null;
  /** Name it had before the last renaming. */
  before: string | null;
}
const NEW_ENTRY: Entry = { state: "waiting", facts: null, error: null, typed: null, include: null, before: null };
interface Done { items: { from: string; to: string }[]; failed: number; undone: boolean }

export default function RenameFiles() {
  const t = useT();
  const texts = t.learn.rename;
  const { files, setFiles, pick } = useDocuments({ accepts: readable, title: texts.choose, refused: texts.notReadable });
  const [entries, setEntries] = useState<Readonly<Record<string, Entry>>>({});
  const [parts, setParts] = useState<NamePart[]>(["date", "kind", "issuer", "number"]);
  const [separator, setSeparator] = useState(" ");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<Done | null>(null);
  const [lanes] = useState(() => createLanes(3));

  const patch = useCallback((path: string, change: Partial<Entry>) => setEntries((all) => ({ ...all, [path]: { ...(all[path] ?? NEW_ENTRY), ...change } })), []);
  const read = useCallback(
    (path: string) => {
      patch(path, { state: "waiting", error: null });
      lanes.add(path, {
        start: () => patch(path, { state: "reading" }),
        work: () => backend.nameFacts(path, passwordFor(path)),
        done: (facts) => patch(path, { state: "done", facts }),
        failed: (error) => patch(path, { state: "failed", error: toApiError(error) }),
      });
    },
    [lanes, patch],
  );
  const asked = useRef(new Set<string>());
  useEffect(() => {
    for (const { path } of files) {
      if (asked.current.has(path)) continue;
      asked.current.add(path);
      read(path);
    }
  }, [files, read]);

  const kindName = (kind: NonNullable<NameFacts["kind"]>) => texts.kinds[kind];
  const rows: NameRow[] = files.map((file) => {
    const [stem, extension] = splitExtension(file.name);
    const entry = entries[file.path] ?? NEW_ENTRY;
    const proposal = entry.facts && parts.length > 0 && entry.before === null ? proposeName(parts, separator, entry.facts, stem, kindName, t.locale) : null;
    const wanted = entry.typed ?? proposal?.name ?? stem;
    const automatic = entry.typed !== null || (proposal?.enough ?? false);
    return { path: file.path, folder: parentFolder(file.path), stem, extension, wanted, included: entry.include ?? (automatic && wanted !== stem) };
  });
  const plans = planNames(rows);
  const chosen = rows.filter((row) => row.included && !plans.get(row.path)!.empty && !plans.get(row.path)!.same);
  const reading = files.filter((file) => ["waiting", "reading"].includes((entries[file.path] ?? NEW_ENTRY).state)).length;
  const stopped = files.filter((file) => entries[file.path]?.state === "stopped");
  const allIn = rows.length > 0 && rows.every((row) => row.included);

  function stop() {
    for (const { path } of files) {
      if (!["waiting", "reading"].includes((entries[path] ?? NEW_ENTRY).state)) continue;
      lanes.drop(path);
      patch(path, { state: "stopped" });
    }
  }
  const remove = useCallback(
    (paths: string[]) => {
      for (const path of paths) {
        lanes.drop(path);
        asked.current.delete(path);
      }
      setFiles((current) => current.filter((file) => !paths.includes(file.path)));
      setEntries((all) => Object.fromEntries(Object.entries(all).filter(([path]) => !paths.includes(path))));
    },
    [lanes, setFiles],
  );

  /** Moves everything known about a file to its new path. */
  function follow(moved: Map<string, string>, change: (path: string) => Partial<Entry>) {
    for (const [from, to] of moved) {
      // A reading still under way would answer for a path that no longer exists.
      lanes.drop(from);
      asked.current.add(to);
    }
    setFiles((current) => current.map((file) => (moved.has(file.path) ? { ...file, path: moved.get(file.path)!, name: fileName(moved.get(file.path)!) } : file)));
    setEntries((all) => Object.fromEntries(Object.entries(all).map(([path, entry]) => (moved.has(path) ? [moved.get(path)!, { ...entry, ...(["waiting", "reading"].includes(entry.state) ? { state: "stopped" as const } : null), ...change(path) }] : [path, entry]))));
  }
  async function rename() {
    if (busy || chosen.length === 0) return;
    setBusy(true);
    try {
      const results = await backend.renameFiles(chosen.map((row) => ({ path: row.path, name: plans.get(row.path)!.name })));
      const good = results.filter((result) => result.to !== null).map(({ from, to }) => ({ from, to: to! }));
      follow(new Map(good.map(({ from, to }) => [from, to])), (path) => ({ include: false, error: null, before: fileName(path) }));
      for (const { from, error } of results) if (error) patch(from, { error });
      setDone({ items: good, failed: results.length - good.length, undone: false });
      announce(texts.done(good.length));
    } catch (error) {
      notifyError(error);
    } finally {
      setBusy(false);
    }
  }
  async function undo() {
    if (busy || !done) return;
    setBusy(true);
    try {
      // Backwards, so that every name is free again when its turn comes.
      const results = await backend.renameFiles(done.items.toReversed().map(({ from, to }) => ({ path: to, name: splitExtension(fileName(from))[0] })));
      const good = results.filter((result) => result.to !== null);
      follow(new Map(good.map(({ from, to }) => [from, to!])), () => ({ before: null, include: null }));
      const left = new Set(results.filter((result) => result.to === null).map((result) => result.from));
      for (const { from, error } of results) if (error) patch(from, { error });
      setDone({ items: left.size > 0 ? done.items.filter(({ to }) => left.has(to)) : good.map(({ from, to }) => ({ from, to: to! })), failed: left.size, undone: left.size === 0 });
      announce(texts.undone(good.length));
    } catch (error) {
      notifyError(error);
    } finally {
      setBusy(false);
    }
  }

  const setInclude = useCallback((path: string, include: boolean) => patch(path, { include, before: null }), [patch]);
  const setTyped = useCallback((path: string, typed: string | null) => patch(path, { typed, include: null, error: null, before: null }), [patch]);
  const unlock = useCallback(
    (path: string, password: string) => {
      rememberPassword(path, password);
      read(path);
    },
    [read],
  );
  const removeOne = useCallback((path: string) => remove([path]), [remove]);
  const example = useMemo(() => files.map((file) => entries[file.path]?.facts).find((facts) => facts && facts.date && facts.kind) ?? null, [files, entries]);

  if (files.length === 0)
    return (
      <DropZone title={texts.drop} action={texts.choose} icon={FilePlus} formats={["docx", "pdf", "jpg"]} onPick={pick}>
        <p className="muted learn-drop-hint">{texts.dropHint}</p>
      </DropZone>
    );
  return (
    <>
      <NamePattern parts={parts} separator={separator} example={example} disabled={busy} onParts={setParts} onSeparator={setSeparator} />
      <div className="tool-bar rename-bar">
        <label className="rename-all">
          <input
            type="checkbox"
            className="tick"
            checked={allIn}
            disabled={busy}
            ref={(element) => {
              if (element) element.indeterminate = !allIn && rows.some((row) => row.included);
            }}
            onChange={() => setEntries((all) => Object.fromEntries(files.map(({ path }) => [path, { ...(all[path] ?? NEW_ENTRY), include: !allIn }])))}
          />
          {texts.all}
        </label>
        <span className="muted">{reading > 0 ? texts.readingCount(files.length - reading, files.length) : t.common.files(files.length)}</span>
        {reading > 0 ? (
          <Button kind="quiet" icon={Square} onClick={stop}>
            {texts.stop}
          </Button>
        ) : stopped.length > 0 ? (
          <Button kind="quiet" icon={RotateCw} onClick={() => stopped.forEach((file) => read(file.path))}>
            {texts.resume}
          </Button>
        ) : null}
        <span className="spacer" />
        <Button icon={FilePlus} disabled={busy} onClick={pick}>
          {texts.add}
        </Button>
        <IconButton icon={ListX} label={texts.clear} disabled={busy} onClick={() => { remove(files.map((file) => file.path)); setDone(null); }} />
      </div>
      <div className="tool-scroll rename-scroll">
        <ul className="rename-list">
          {rows.map((row, i) => {
            const plan = plans.get(row.path)!;
            return (
              <RenameRow
                key={row.path}
                file={files[i]}
                entry={entries[row.path] ?? NEW_ENTRY}
                wanted={row.wanted}
                extension={row.extension}
                included={row.included}
                name={plan.name}
                note={noteOf(row, plan, entries[row.path] ?? NEW_ENTRY)}
                disabled={busy}
                onInclude={setInclude}
                onTyped={setTyped}
                onUnlock={unlock}
                onRetry={read}
                onRemove={removeOne}
              />
            );
          })}
        </ul>
      </div>
      {done && (done.items.length > 0 || done.failed > 0) ? (
        <div className="learn-done" role="status">
          <span>
            <strong>{done.undone ? texts.undone(done.items.length) : texts.done(done.items.length)}</strong>
            {done.failed > 0 ? texts.failed(done.failed) : null}
          </span>
          <span className="spacer" />
          {done.undone || done.items.length === 0 ? null : (
            <Button icon={Undo2} disabled={busy} onClick={() => void undo()}>
              {texts.undo}
            </Button>
          )}
          <IconButton icon={X} label={t.common.close} onClick={() => setDone(null)} />
        </div>
      ) : null}
      <footer className="action-bar">
        <span className="spacer" />
        <span className="rename-warning">
          <CircleAlert size={16} aria-hidden />
          {parts.length === 0 ? texts.emptyPattern : texts.changes}
        </span>
        <Button kind="main" className="btn-big" disabled={busy || chosen.length === 0} onClick={() => void rename()}>
          {busy ? texts.running : chosen.length > 0 ? texts.run(chosen.length) : texts.runNone}
        </Button>
      </footer>
    </>
  );
}

type Note = "empty" | "repeated" | "cleaned" | "same" | "little" | null;
function noteOf(row: NameRow, plan: PlannedName, entry: Entry): Note {
  if (entry.before !== null || (entry.state !== "done" && entry.typed === null)) return null;
  if (row.included) return plan.empty ? "empty" : plan.repeated ? "repeated" : plan.cleaned ? "cleaned" : plan.same ? "same" : null;
  return entry.typed === null && entry.include === null ? (plan.same && entry.facts?.kind ? "same" : "little") : null;
}

interface RenameRowProps {
  file: FileInfo;
  entry: Entry;
  wanted: string;
  extension: string;
  included: boolean;
  /** What it will be called in the end. */
  name: string;
  note: Note;
  disabled: boolean;
  onInclude: (path: string, include: boolean) => void;
  onTyped: (path: string, typed: string | null) => void;
  onUnlock: (path: string, password: string) => void;
  onRetry: (path: string) => void;
  onRemove: (path: string) => void;
}
const RenameRow = memo(function RenameRow({ file, entry, wanted, extension, included, name, note, disabled, onInclude, onTyped, onUnlock, onRetry, onRemove }: RenameRowProps) {
  const t = useT();
  const texts = t.learn.rename;
  const [asking, setAsking] = useState(false);
  const { path } = file;
  const loading = entry.state === "waiting" || entry.state === "reading";
  const renamed = entry.before !== null;
  const text = note === "empty" ? texts.emptyName : note === "repeated" ? texts.repeated(name + extension) : note === "cleaned" ? texts.becomes(name + extension) : note === "same" ? texts.same : note === "little" ? texts.little : null;
  return (
    <li className="rename-row" data-out={(!included && !renamed) || undefined}>
      <input type="checkbox" className="tick" aria-label={texts.include(file.name)} checked={included} disabled={disabled || (loading && entry.typed === null)} onChange={(event) => onInclude(path, event.target.checked)} />
      <FormatBadge format={file.format!} size="s" />
      <span className="rename-old">
        <FileName name={renamed ? entry.before! : file.name} />
      </span>
      <ArrowRight size={16} aria-hidden />
      <div className="rename-new">
        {renamed ? (
          <strong className="rename-final">
            <FileName name={file.name} />
          </strong>
        ) : loading && entry.typed === null ? (
          <span className="rename-loading">{texts.reading}</span>
        ) : (
          <label className="learn-suffix">
            <input
              className="input"
              aria-label={texts.newName(file.name)}
              aria-describedby={text ? `note-${path}` : undefined}
              aria-invalid={note === "empty"}
              title={wanted}
              value={wanted}
              maxLength={150}
              spellCheck={false}
              disabled={disabled}
              onChange={(event) => onTyped(path, event.target.value)}
            />
            <span>{extension}</span>
          </label>
        )}
        {entry.error ? (
          <p className="rename-note rename-error">
            <span title={entry.error.detail || undefined}>{t.errors.title[entry.error.code]}</span>
            {entry.error.code === "password" ? (
              <button type="button" onClick={() => setAsking(true)}>
                <KeyRound size={13} aria-hidden />
                {t.jobs.enterPassword}
              </button>
            ) : entry.state === "failed" ? (
              <button type="button" onClick={() => onRetry(path)}>
                {t.common.retry}
              </button>
            ) : null}
          </p>
        ) : entry.state === "stopped" ? (
          <p className="rename-note">{texts.stopped}</p>
        ) : text ? (
          <p id={`note-${path}`} className="rename-note" data-strong={note === "repeated" || note === "cleaned" || note === "empty" || undefined}>
            {text}
          </p>
        ) : null}
      </div>
      <span className="rename-actions">
        {entry.typed !== null && entry.facts && !renamed ? <IconButton icon={RotateCcw} size={15} label={texts.restore(file.name)} disabled={disabled} onClick={() => onTyped(path, null)} /> : null}
        <IconButton icon={X} size={15} label={`${t.common.remove}: ${file.name}`} disabled={disabled} onClick={() => onRemove(path)} />
      </span>
      {asking ? (
        <PasswordDialog
          name={file.name}
          onClose={() => setAsking(false)}
          onSubmit={(password) => {
            setAsking(false);
            onUnlock(path, password);
          }}
        />
      ) : null}
    </li>
  );
});
