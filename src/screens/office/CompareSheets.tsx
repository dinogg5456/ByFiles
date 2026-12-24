import { ArrowLeftRight, CircleCheck, FilePlus, RotateCw } from "lucide-react";
import { useEffect, useId, useMemo, useState, type CSSProperties } from "react";
import { Button, IconButton } from "../../components/controls";
import { FileName } from "../../components/FileName";
import { FormatBadge } from "../../components/FormatBadge";
import { useT } from "../../i18n";
import type { CompareOptions, CompareReport, FileInfo, SheetInfo } from "../../lib/api";
import { backend } from "../../lib/backend";
import { useStore } from "../../lib/store";
import { draggingStore, useIntake } from "../../state/intake";
import { announce, notify } from "../../state/ui";
import { Results, useRuns } from "./Results";
import { ChangeTable } from "./SheetChanges";
import { inspectFor, LOADING, pickFor, useScan, useSheets, type Known } from "./SheetFiles";
import { changeCount, guessKey, isUnchanged, sharedColumns, type ChangeFilter } from "./SheetLogic";
import { ReadError, SheetFacts, SheetRunBar } from "./SheetParts";

type Pair = [before: FileInfo | null, after: FileInfo | null];
interface Question { before: string; after: string; options: CompareOptions }
const NONE: SheetInfo[] = [];
const NOTHING: string[] = [];
/** One comparison at a time, always the last one asked for. */
const TOPIC = ["pair"];
const compare = (_: string, question: Question | null) => backend.compareSheets(question!.before, question!.after, question!.options);

export default function CompareSheets() {
  const t = useT();
  const c = t.sheetTools.compare;
  const { ids, run } = useRuns();
  const [pair, setPair] = useState<Pair>([null, null]);
  const [before, after] = pair;
  const paths = useMemo(() => pair.flatMap((file) => (file ? [file.path] : [])), [pair]);
  const { known, refresh } = useSheets(paths);
  /** undefined follows the guess; null is "by content". */
  const [chosenKey, setChosenKey] = useState<string | null | undefined>(undefined);
  const [ignoreCase, setIgnoreCase] = useState(false);
  const [ignoreSpaces, setIgnoreSpaces] = useState(false);
  const [filter, setFilter] = useState<ChangeFilter>("all");

  const states = [before, after].map((file) => (file ? known(file.path) : null));
  const sheets = states.map((state) => (state?.state === "ready" ? state.value : NONE));
  const isTwice = before !== null && before.path === after?.path;
  const isReady = !isTwice && states.every((state) => state?.state === "ready");
  const shared = useMemo(() => (isReady ? sharedColumns(sheets[0], sheets[1]) : NOTHING), [isReady, sheets[0], sheets[1]]);
  const guess = useMemo(() => guessKey(shared, [...sheets[0], ...sheets[1]]), [shared, sheets[0], sheets[1]]);
  const key = chosenKey === null || (chosenKey && shared.includes(chosenKey)) ? chosenKey : guess;

  const question = useMemo<Question | null>(
    () => (isReady && before && after ? { before: before.path, after: after.path, options: { key, ignoreCase, ignoreSpaces } } : null),
    [isReady, before, after, key, ignoreCase, ignoreSpaces],
  );
  const { answers, refresh: compareAgain } = useScan(1, compare, question ? TOPIC : NOTHING, question);
  const answer = answers.pair;
  const isFresh = question !== null && answer?.input === question;
  // While options change, the previous result of the same two files stays in sight.
  const isSamePair = question !== null && answer?.input?.before === question.before && answer.input.after === question.after;
  const result: Known<CompareReport> | null = question === null ? null : isFresh || (isSamePair && answer.known.state === "ready") ? answer.known : LOADING;
  const report = result?.state === "ready" ? result.value : null;

  useEffect(() => {
    if (isFresh && report) announce(c.announce(changeCount(report, "all")));
  }, [isFresh, report, c]);

  function put(side: 0 | 1, file: FileInfo) {
    setPair((current) => (side === 0 ? [file, current[1]] : [current[0], file]));
    setFilter("all");
    refresh(file.path);
  }
  async function add(added: string[]) {
    const good = await inspectFor("sheets", added);
    if (good.length === 0) return;
    if (good.length > 2) notify(t.sheetTools.onlyTwo);
    if (good.length === 1) return put(before ? 1 : 0, good[0]);
    put(0, good[0]);
    put(1, good[1]);
  }
  async function pickSide(side: 0 | 1) {
    const good = await inspectFor("sheets", await pickFor("sheets", false));
    if (good[0]) put(side, good[0]);
  }
  const pickNext = async () => add(await pickFor("sheets", !before && !after));
  useIntake({ add: (added) => void add(added), pick: () => void pickNext() });

  const unchanged = report !== null && isUnchanged(report);
  const problem =
    !before || !after ? c.problem.two
    : isTwice ? c.problem.twice
    : states.some((state) => state?.state === "failed") || result?.state === "failed" ? c.problem.failed
    : !isReady ? t.sheetTools.waitReading
    : !isFresh || !report ? c.working
    : unchanged ? c.problem.same
    : null;

  const slot = (side: 0 | 1) => <Slot side={side} file={pair[side]} known={states[side]} onPick={() => void pickSide(side)} onRetry={(path) => refresh(path)} />;
  return (
    <>
      <Results ids={ids.slice(0, 1)} />
      <div className="tool-scroll compare" data-waiting={!before || !after || undefined}>
        <div className="compare-pair">
          {slot(0)}
          <IconButton icon={ArrowLeftRight} label={c.swap} className="compare-swap" disabled={!before && !after} onClick={() => setPair([after, before])} />
          {slot(1)}
        </div>
        {!before || !after ? (
          <p className="compare-hint muted">{c.dropHint}</p>
        ) : isTwice ? (
          <p className="compare-hint">{c.problem.twice}</p>
        ) : (
          <>
            <div className="compare-options">
              <KeyPicker columns={shared} value={key} disabled={!isReady} onChange={setChosenKey} />
              <Button aria-pressed={ignoreCase} onClick={() => setIgnoreCase(!ignoreCase)}>
                {c.ignoreCase}
              </Button>
              <Button aria-pressed={ignoreSpaces} onClick={() => setIgnoreSpaces(!ignoreSpaces)}>
                {c.ignoreSpaces}
              </Button>
              <IconButton icon={RotateCw} label={c.again} disabled={!isReady} onClick={() => { refresh(before.path); refresh(after.path); compareAgain("pair"); }} />
            </div>
            {result === null ? null : result.state === "failed" ? (
              <div className="stage-message">
                <ReadError full error={result.error} name={c.table} onRetry={() => compareAgain("pair")} />
              </div>
            ) : result.state === "loading" ? (
              <Working label={c.working} />
            ) : unchanged ? (
              <div className="same" data-stale={!isFresh || undefined}>
                <CircleCheck size={42} strokeWidth={1.5} aria-hidden />
                <h2>{c.same}</h2>
                <p>{ignoreCase || ignoreSpaces ? c.sameIgnoring : c.sameBody}</p>
                <p className="muted">{c.sameNote}</p>
              </div>
            ) : (
              <ChangeTable report={result.value} filter={filter} onFilter={setFilter} isStale={!isFresh} />
            )}
          </>
        )}
      </div>
      <SheetRunBar label={c.save} problem={problem} onRun={() => question && void run({ kind: "compareSheets", options: question.options }, [[question.before, question.after]])} />
    </>
  );
}

function Slot({ side, file, known, onPick, onRetry }: { side: 0 | 1; file: FileInfo | null; known: Known<SheetInfo[]> | null; onPick: () => void; onRetry: (path: string) => void }) {
  const t = useT();
  const c = t.sheetTools.compare;
  const dragging = useStore(draggingStore, (count) => count > 0);
  const label = side === 0 ? c.before : c.after;
  if (!file)
    return (
      <button type="button" className="slot slot-empty" data-dragging={dragging || undefined} aria-label={c.choose(label)} onClick={onPick}>
        <FormatBadge format="xlsx" size="l" />
        <span className="slot-side">{label}</span>
        <span className="muted">{side === 0 ? c.dropBefore : c.dropAfter}</span>
        <span className="btn btn-plain">
          <FilePlus size={16} aria-hidden />
          {t.sheetTools.chooseFile}
        </span>
      </button>
    );
  return (
    <div className="slot">
      <button type="button" className="slot-file" aria-label={c.change(label, file.name)} title={t.sheetTools.changeFile} onClick={onPick}>
        <FormatBadge format={file.format!} />
        <span className="row-text">
          <span className="slot-side">{label}</span>
          <FileName name={file.name} />
          {known?.state === "failed" ? null : <SheetFacts known={known ?? LOADING} />}
        </span>
      </button>
      {known?.state === "failed" ? <ReadError error={known.error} name={file.name} onRetry={() => onRetry(file.path)} /> : null}
    </div>
  );
}

function KeyPicker({ columns, value, disabled, onChange }: { columns: readonly string[]; value: string | null; disabled: boolean; onChange: (column: string | null) => void }) {
  const t = useT();
  const c = t.sheetTools.compare;
  const id = useId();
  return (
    <div className="key-picker" title={c.keyHint}>
      <label htmlFor={id}>{c.key}</label>
      {/* "=" keeps a column called "" apart from "by content". */}
      <select id={id} className="input" aria-describedby={`${id}-hint`} disabled={disabled} value={value === null ? "" : `=${value}`} onChange={(event) => onChange(event.target.value === "" ? null : event.target.value.slice(1))}>
        <option value="">{c.keyNone}</option>
        {columns.map((column) => (
          <option key={column} value={`=${column}`}>
            {column}
          </option>
        ))}
      </select>
      <span id={`${id}-hint`} className="sr-only">
        {c.keyHint}
      </span>
    </div>
  );
}

/** Same shape as the result, so nothing moves when it arrives. */
function Working({ label }: { label: string }) {
  return (
    <div className="working" role="status" aria-label={label}>
      <div className="change-kinds">
        {[0, 1, 2, 3].map((i) => (
          <span key={i} className="bone" />
        ))}
      </div>
      {[62, 84, 48, 70, 91, 55, 77].map((width, i) => (
        <span key={i} className="bone bone-row" style={{ "--width": `${width}%` } as CSSProperties} />
      ))}
    </div>
  );
}
