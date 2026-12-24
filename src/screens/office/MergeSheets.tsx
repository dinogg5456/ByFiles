import { ArrowDownAZ, FilePlus, GripVertical, TriangleAlert, X } from "lucide-react";
import { memo, useId, useMemo, useState, type CSSProperties } from "react";
import { Button, IconButton, Toggle } from "../../components/controls";
import { DropZone } from "../../components/DropZone";
import { FileName } from "../../components/FileName";
import { FormatBadge } from "../../components/FormatBadge";
import { SortableArea, useSortableItem } from "../../components/Sortable";
import { useT } from "../../i18n";
import type { FileInfo, SheetInfo } from "../../lib/api";
import { formatLook } from "../../lib/formats";
import { Results, useRuns } from "./Results";
import { useFileList, useSheets, type Known } from "./SheetFiles";
import { EXCEL_ROWS, lookalikes, resultColumns, sourcesOf, totalRows, type ResultColumn, type Source } from "./SheetLogic";
import { ReadError, SheetFacts, SheetRunBar } from "./SheetParts";

type Mode = "stack" | "tabs";

export default function MergeSheets() {
  const t = useT();
  const m = t.sheetTools.merge;
  const { ids, run } = useRuns();
  const { files, pick, remove, move, sort } = useFileList("sheets", (path) => refresh(path));
  const paths = useMemo(() => files.map((file) => file.path), [files]);
  const { known, refresh } = useSheets(paths);
  const [mode, setMode] = useState<Mode>("stack");
  const [sourceColumn, setSourceColumn] = useState(false);

  if (files.length === 0)
    return (
      <>
        <Results ids={ids} />
        <DropZone title={m.drop} action={t.common.chooseFiles} icon={FilePlus} formats={["csv", "xlsx", "ods"]} onPick={pick} />
      </>
    );

  const states = files.map((file) => known(file.path));
  const isLoading = states.some((state) => state.state === "loading");
  const sources = sourcesOf(files.map((file, i) => ({ name: file.name, sheets: valueOf(states[i]) })));
  const rows = totalRows(sources.map((source) => source.info));
  const problem =
    files.length < 2 ? m.needTwo
    : states.some((state) => state.state === "failed") ? t.sheetTools.fixFiles
    : isLoading ? t.sheetTools.waitReading
    : sources.length === 0 ? m.needData
    : mode === "stack" && rows >= EXCEL_ROWS ? m.tooLong(rows, EXCEL_ROWS - 1)
    : null;

  return (
    <>
      <Results ids={ids} />
      <div className="tool-split">
        <div className="merge-files">
          <div className="tool-bar">
            <span className="muted">{t.common.files(files.length)}</span>
            <span className="spacer" />
            <Button kind="quiet" icon={ArrowDownAZ} disabled={files.length < 2} title={t.pdf.sortByName} onClick={sort}>
              {t.pdf.sortByName}
            </Button>
            <Button icon={FilePlus} onClick={pick}>
              {t.sheetTools.addFiles}
            </Button>
          </div>
          <div className="tool-scroll">
            <SortableArea ids={paths} layout="list" onMove={move}>
              <ol className="merge-list" aria-label={m.order}>
                {files.map((file, i) => (
                  <MergeRow key={file.path} file={file} position={i + 1} known={states[i]} onRemove={remove} onRetry={refresh} />
                ))}
              </ol>
            </SortableArea>
          </div>
        </div>
        <aside className="merge-result">
          <ModePicker mode={mode} onChange={setMode} />
          {mode === "stack" ? (
            <div className="toggle-row">
              <span>
                {m.source}
                <small>{m.sourceHint}</small>
              </span>
              <Toggle label={m.source} checked={sourceColumn} onChange={setSourceColumn} />
            </div>
          ) : null}
          <section className="outcome" aria-label={m.result} aria-busy={isLoading}>
            <h2>{m.result}</h2>
            {sources.length === 0 ? <p className="muted">{isLoading ? m.waiting : m.needData}</p> : mode === "stack" ? <Columns sources={sources} rows={rows} sourceColumn={sourceColumn} /> : <Tabs sources={sources} />}
          </section>
        </aside>
      </div>
      <SheetRunBar label={m.action[mode](files.length)} problem={problem} onRun={() => void run({ kind: "mergeSheets", mode, sourceColumn: mode === "stack" && sourceColumn }, [paths])} />
    </>
  );
}

const valueOf = (known: Known<SheetInfo[]>) => (known.state === "ready" ? known.value : []);

const MergeRow = memo(function MergeRow({ file, position, known, onRemove, onRetry }: { file: FileInfo; position: number; known: Known<SheetInfo[]>; onRemove: (path: string) => void; onRetry: (path: string) => void }) {
  const t = useT();
  const { itemRef, itemStyle, handle, isDragging } = useSortableItem(file.path);
  return (
    <li ref={itemRef} style={itemStyle} className="merge-row" data-lifted={isDragging || undefined}>
      <button type="button" className="grip" {...handle} aria-label={t.sort.handle(file.name)}>
        <GripVertical size={18} aria-hidden />
      </button>
      <span className="merge-position">{position.toLocaleString(t.locale)}</span>
      <FormatBadge format={file.format!} />
      <span className="row-text">
        <FileName name={file.name} />
        {known.state === "failed" ? <ReadError error={known.error} name={file.name} onRetry={() => onRetry(file.path)} /> : <SheetFacts known={known} />}
      </span>
      <IconButton icon={X} label={`${t.common.remove}: ${file.name}`} onClick={() => onRemove(file.path)} />
    </li>
  );
});

const MODES: Mode[] = ["stack", "tabs"];
function ModePicker({ mode, onChange }: { mode: Mode; onChange: (mode: Mode) => void }) {
  const t = useT();
  const name = useId();
  return (
    <fieldset className="mode-cards" style={{ "--c": formatLook("xlsx").color } as CSSProperties}>
      <legend>{t.sheetTools.merge.mode}</legend>
      {MODES.map((value) => (
        <label key={value}>
          <input type="radio" name={name} checked={mode === value} onChange={() => onChange(value)} />
          <ModePicture mode={value} />
          <span className="mode-text">
            {t.sheetTools.merge.modes[value][0]}
            <small>{t.sheetTools.merge.modes[value][1]}</small>
          </span>
        </label>
      ))}
    </fieldset>
  );
}

/** Two little tables on the left; on the right, one long table or a book with a tab for each. */
function ModePicture({ mode }: { mode: Mode }) {
  const table = (x: number, y: number, rows: number, second = false) =>
    Array.from({ length: rows }, (_, row) => [0, 1, 2].map((col) => <rect key={`${row}${col}`} className={second ? "picture-second" : "picture-first"} x={x + col * 12} y={y + row * 7} width="11" height="6" />));
  const head = (x: number, y: number) => <rect className="picture-head" x={x} y={y} width="35" height="6" />;
  return (
    <svg viewBox="0 0 126 62" aria-hidden>
      {head(4, 3)}
      {table(4, 10, 2)}
      {head(4, 35)}
      {table(4, 42, 2, true)}
      <path className="picture-arrow" d="M50 31h16m-6-6 6 6-6 6" />
      {mode === "stack" ? (
        <g className="picture-result">
          {head(80, 13)}
          {table(80, 20, 2)}
          {table(80, 34, 2, true)}
        </g>
      ) : (
        <g className="picture-result">
          <rect className="picture-page" x="75" y="6" width="47" height="38" rx="2" />
          {head(81, 12)}
          {table(81, 19, 3)}
          <path className="picture-first" d="M77 44h20v8a2 2 0 0 1-2 2H79a2 2 0 0 1-2-2Z" />
          <path className="picture-second" d="M99 44h20v8a2 2 0 0 1-2 2h-16a2 2 0 0 1-2-2Z" />
        </g>
      )}
    </svg>
  );
}

const SHOWN = 40;
const SHOWN_PARTIAL = 12;

function Columns({ sources, rows, sourceColumn }: { sources: Source[]; rows: number; sourceColumn: boolean }) {
  const t = useT();
  const m = t.sheetTools.merge;
  const columns = useMemo(() => resultColumns(sources), [sources]);
  const twins = useMemo(() => lookalikes(columns, sources.length), [columns, sources.length]);
  const partial = columns.filter((column) => column.missing.length > 0);
  const everywhere = columns.filter((column) => column.missing.length === 0);
  const place = (i: number) => (sources[i].sheet ? `${sources[i].file} › ${sources[i].sheet}` : sources[i].file);
  function where({ missing }: ResultColumn) {
    const present = sources.length - missing.length;
    if (missing.length <= 2 && missing.length < present) return m.missingIn(missing.map(place));
    if (present === 1) return m.onlyIn(place(sources.findIndex((_, i) => !missing.includes(i))));
    return m.foundIn(present, sources.length);
  }
  const title = (column: ResultColumn) => column.name || t.sheetTools.noName(columns.indexOf(column) + 1);
  return (
    <>
      <p className="outcome-size">{m.stackSize(rows, columns.length + (sourceColumn ? 1 : 0))}</p>
      {partial.length > 0 ? (
        <div className="warning">
          <h3>
            <TriangleAlert size={16} aria-hidden />
            {m.partial(partial.length)}
          </h3>
          <ul>
            {partial.slice(0, SHOWN_PARTIAL).map((column) => (
              <li key={column.key}>
                <strong>{title(column)}</strong>
                <small>{where(column)}</small>
              </li>
            ))}
          </ul>
          {partial.length > SHOWN_PARTIAL ? <p>{m.more(partial.length - SHOWN_PARTIAL)}</p> : null}
          {twins.slice(0, 3).map(([a, b]) => (
            <p key={`${a}|${b}`} className="warning-twin">
              {m.lookalike(a, b)}
            </p>
          ))}
          <p>{m.partialHint}</p>
        </div>
      ) : null}
      {everywhere.length > 0 ? (
        <>
          <h3>{partial.length > 0 ? m.everywhere : m.allMatch}</h3>
          <ul className="column-chips">
            {sourceColumn ? <li data-new>{m.sourceColumn}</li> : null}
            {everywhere.slice(0, SHOWN).map((column) => (
              <li key={column.key}>{title(column)}</li>
            ))}
            {everywhere.length > SHOWN ? <li data-more>{m.more(everywhere.length - SHOWN)}</li> : null}
          </ul>
        </>
      ) : null}
    </>
  );
}

function Tabs({ sources }: { sources: Source[] }) {
  const t = useT();
  const m = t.sheetTools.merge;
  return (
    <>
      <p className="outcome-size">{m.tabsSize(sources.length)}</p>
      <p className="muted">{m.tabNames}</p>
      <ol className="tab-list">
        {sources.slice(0, SHOWN).map((source, i) => (
          <li key={i}>
            <strong title={source.file}>{source.file.replace(/\.[^.]+$/, "")}</strong>
            {source.sheet ? <small>{source.sheet}</small> : null}
          </li>
        ))}
      </ol>
      {sources.length > SHOWN ? <p className="muted">{m.more(sources.length - SHOWN)}</p> : null}
    </>
  );
}
