import { FileStack, FileUp } from "lucide-react";
import { useMemo, useState } from "react";
import { Button, Field, RadioList } from "../../components/controls";
import { DropZone } from "../../components/DropZone";
import { FileName } from "../../components/FileName";
import { FormatBadge } from "../../components/FormatBadge";
import { useT } from "../../i18n";
import type { FileInfo, SheetInfo, SplitBy } from "../../lib/api";
import { useIntake } from "../../state/intake";
import { notify } from "../../state/ui";
import { Results, useRuns } from "./Results";
import { inspectFor, pickFor, useSheets } from "./SheetFiles";
import { MAX_PARTS, niceSize, partRange, rowParts, sampleValues } from "./SheetLogic";
import { ReadError, SampleTable, SheetFacts, SheetRunBar } from "./SheetParts";

type By = SplitBy["by"];
const WAYS: By[] = ["sheets", "rows", "column"];
const NONE: SheetInfo[] = [];
const NO_PATHS: string[] = [];

export default function SplitSheet() {
  const t = useT();
  const s = t.sheetTools.split;
  const { ids, run } = useRuns();
  const [file, setFile] = useState<FileInfo | null>(null);
  const paths = useMemo(() => (file ? [file.path] : NO_PATHS), [file]);
  const { known: knownOf, refresh } = useSheets(paths);
  /** null until the person chooses: then the file decides. */
  const [chosenWay, setChosenWay] = useState<By | null>(null);
  /** null until the person types: then the sheet decides. */
  const [chosenSize, setSize] = useState<number | null>(null);
  const [chosenSheet, setChosenSheet] = useState<string | null>(null);
  const [column, setColumn] = useState<string | null>(null);

  async function add(added: string[]) {
    const good = await inspectFor("sheets", added);
    if (good.length === 0) return;
    if (good.length > 1) notify(t.sheetTools.onlyFirst(good[0].name));
    setFile(good[0]);
    refresh(good[0].path);
    if (good[0].path === file?.path) return;
    setChosenWay(null);
    setChosenSheet(null);
    setSize(null);
    setColumn(null);
  }
  const pick = async () => add(await pickFor("sheets", false));
  useIntake({ add: (added) => void add(added), pick: () => void pick() });

  if (!file)
    return (
      <>
        <Results ids={ids} />
        <DropZone title={s.drop} action={t.sheetTools.chooseFile} icon={FileUp} formats={["xlsx"]} onPick={() => void pick()} />
      </>
    );

  const known = knownOf(file.path);
  const sheets = known.state === "ready" ? known.value.filter((sheet) => sheet.columns.length > 0) : NONE;
  const by = chosenWay ?? (sheets.length === 1 ? "column" : "sheets");
  const sheet = sheets.find((item) => item.name === chosenSheet) ?? sheets[0];
  const size = chosenSize ?? niceSize(sheet?.rows ?? 0);
  const validColumn = column !== null && sheet?.columns.includes(column) ? column : null;
  const count = !sheet ? null : by === "sheets" ? sheets.length : by === "rows" ? rowParts(sheet.rows, size) : null;
  const problem =
    known.state === "loading" ? s.problem.loading
    : known.state === "failed" ? s.problem.failed
    : !sheet ? s.problem.empty
    : by === "sheets" ? (sheets.length < 2 ? s.problem.oneSheet : null)
    : by === "rows" ? (size < 1 ? s.problem.size : size >= sheet.rows ? s.problem.onePart(sheet.rows) : rowParts(sheet.rows, size) > MAX_PARTS ? s.problem.tooMany(MAX_PARTS) : null)
    : validColumn === null ? s.problem.column
    : null;
  // Rust takes null as the first sheet, empty or not, so the name goes always.
  const split: SplitBy = by === "sheets" ? { by } : by === "rows" ? { by, count: size, sheet: sheet?.name ?? null } : { by, column: validColumn ?? "", sheet: sheet?.name ?? null };

  return (
    <>
      <Results ids={ids} />
      <div className="tool-split">
        <div className="tool-side">
          <div className="split-file">
            <FormatBadge format={file.format!} />
            <span className="row-text">
              <FileName name={file.name} />
              {known.state === "failed" ? <small>{t.sheetTools.unreadable}</small> : <SheetFacts known={known} />}
            </span>
            <Button icon={FileStack} onClick={() => void pick()} aria-label={t.sheetTools.changeFile} title={t.sheetTools.changeFile} />
          </div>
          <RadioList label={s.how} value={by} choices={WAYS.map((value) => ({ value, label: s.by[value][0], hint: s.by[value][1] }))} onChange={setChosenWay} />
          {by === "sheets" ? null : (
            <div className="split-settings">
              {sheets.length > 1 ? (
                <Field label={t.sheetTools.sheet}>
                  {(field) => (
                    <select {...field} className="input" value={sheet.name} onChange={(event) => setChosenSheet(event.target.value)}>
                      {sheets.map((item) => (
                        <option key={item.name} value={item.name}>{item.name}</option>
                      ))}
                    </select>
                  )}
                </Field>
              ) : null}
              {by === "rows" ? (
                <Field label={s.size} hint={s.sizeHint}>
                  {(field) => <input {...field} className="input size-input" inputMode="numeric" value={size === 0 ? "" : size.toLocaleString(t.locale)} onChange={(event) => setSize(Math.min(9_999_999, Number(event.target.value.replace(/\D/g, ""))))} />}
                </Field>
              ) : null}
              {by === "column" && sheet ? (
                <Field label={s.column} hint={s.columnHint}>
                  {(field) => (
                    <select {...field} className="input" value={validColumn ?? ""} onChange={(event) => setColumn(event.target.value)}>
                      <option value="" disabled>
                        {s.chooseColumn}
                      </option>
                      {[...new Set(sheet.columns)].filter((name) => name.trim()).map((name) => (
                        <option key={name} value={name}>{name}</option>
                      ))}
                    </select>
                  )}
                </Field>
              ) : null}
            </div>
          )}
        </div>
        <div className="tool-scroll split-stage" aria-busy={known.state === "loading"}>
          {known.state === "failed" ? (
            <div className="stage-message">
              <ReadError full error={known.error} name={file.name} onRetry={() => refresh(file.path)} />
            </div>
          ) : known.state === "loading" ? (
            <div className="sample sample-loading" />
          ) : !sheet ? (
            <p className="stage-message muted">{s.problem.empty}</p>
          ) : (
            <>
              <Parts format={file.format === "csv" ? "csv" : "xlsx"} by={by} sheets={sheets} sheet={sheet} count={count} size={size} column={validColumn} />
              <section className="split-sample">
                <h2>{sheets.length > 1 ? s.sampleOf(sheet.name) : s.sample}</h2>
                <SampleTable sheet={sheet} label={s.sampleOf(sheet.name)} chosen={by === "column" ? validColumn : undefined} onChoose={by === "column" ? setColumn : undefined} />
              </section>
            </>
          )}
        </div>
      </div>
      <SheetRunBar label={s.action(problem ? null : count)} problem={problem} onRun={() => void run({ kind: "splitSheet", split }, [[file.path]])} />
    </>
  );
}

const SHOWN = 6;

/** What comes out, as a row of little sheets. */
function Parts({ format, by, sheets, sheet, count, size, column }: { format: string; by: By; sheets: SheetInfo[]; sheet: SheetInfo; count: number | null; size: number; column: string | null }) {
  const t = useT();
  const s = t.sheetTools.split;
  const values = column === null ? [] : sampleValues(sheet, column);
  const parts: [name: string, note: string][] =
    by === "sheets" ? sheets.slice(0, SHOWN).map((item) => [item.name, t.sheetTools.rows(item.rows)])
    : by === "rows" ? Array.from({ length: Math.min(SHOWN, count ?? 0) }, (_, i) => [s.part(i + 1), s.range(...partRange(i + 1, sheet.rows, size))])
    : values.map((value) => [value, ""]);
  const more = count === null ? 0 : count - parts.length;
  return (
    <section className="parts">
      <h2 role="status">{count === 0 ? s.size : count !== null ? s.willGet(count) : column === null ? s.onePerValue : s.onePerValueOf(column)}</h2>
      <p className="muted">{by === "column" ? (values.length > 0 ? `${s.forExample}:` : s.problem.column) : by === "rows" ? s.allRows(sheet.rows) : t.sheetTools.sheets(sheets.length)}</p>
      <ul>
        {parts.map(([name, note], i) => (
          <li key={i}>
            <FormatBadge format={format} />
            <span>
              <strong title={name}>{name}</strong>
              {note ? <small>{note}</small> : null}
            </span>
          </li>
        ))}
        {more > 0 ? <li className="muted">{s.more(more)}</li> : null}
      </ul>
    </section>
  );
}
