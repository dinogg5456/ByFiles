// Pieces shared by Unir, Dividir, Comparar and Buscar y reemplazar.
import { RotateCw, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";
import { Button, IconButton } from "../../components/controls";
import { useT } from "../../i18n";
import type { ApiError, SheetInfo } from "../../lib/api";
import { OutputMenu } from "../OutputMenu";
import type { Known } from "./SheetFiles";
import { totalRows } from "./SheetLogic";

/** Like the bar of the PDF tools, with its own note. */
export function SheetRunBar({ label, problem, note, onRun }: { label: string; /** Why it cannot run yet. */ problem: string | null; note?: string; onRun: () => void }) {
  const t = useT();
  return (
    <footer className="action-bar">
      <OutputMenu />
      <span className="spacer" />
      <span className="muted run-note office-note" role="status">
        {problem ?? note ?? t.sheetTools.keepsOriginals}
      </span>
      <Button kind="main" className="btn-big" disabled={problem !== null} onClick={onRun}>
        {label}
      </Button>
    </footer>
  );
}

/** A file that could not be read, in one or two lines, with the way out. */
export function ReadError({ error, name, full, onRetry }: { error: ApiError; name: string; /** With what to do about it, where there is room. */ full?: boolean; onRetry: () => void }) {
  const t = useT();
  // "The conversion failed" makes no sense here.
  const readable = (code: ApiError["code"]) => (code === "failed" || code === "unsupported" ? t.sheetTools.unreadable : t.errors.title[code]);
  const locked = error.code === "password";
  const hint = error.code === "failed" || error.code === "unsupported" ? "" : ` ${t.errors.hint[error.code]}`;
  return (
    <span className="read-error">
      <TriangleAlert size={14} aria-hidden />
      <span title={`${full || locked ? "" : hint.trim()}\n${error.detail}`.trim() || undefined}>{locked ? t.sheetTools.locked : `${readable(error.code)}.${full ? hint : ""}`}</span>
      {locked ? null : <IconButton icon={RotateCw} size={15} label={t.sheetTools.readAgain(name)} onClick={onRetry} />}
    </span>
  );
}

/** "3 hojas  1.240 filas  8 columnas" */
export function SheetFacts({ known }: { known: Known<SheetInfo[]> }) {
  const t = useT();
  if (known.state !== "ready") return <small>{t.sheetTools.reading}</small>;
  const used = known.value.filter((sheet) => sheet.columns.length > 0);
  if (used.length === 0) return <small>{t.sheetTools.noData}</small>;
  return (
    <small>
      {used.length > 1 ? <span>{t.sheetTools.sheets(used.length)}</span> : null}
      <span>{t.sheetTools.rows(totalRows(used))}</span>
      <span>{t.sheetTools.columns(Math.max(...used.map((sheet) => sheet.columns.length)))}</span>
    </small>
  );
}

/** The first rows of a sheet. With onChoose, the titles are buttons. */
export function SampleTable({ sheet, label, chosen, onChoose, corner }: { sheet: SheetInfo; label: string; chosen?: string | null; onChoose?: (column: string) => void; corner?: ReactNode }) {
  const t = useT();
  const title = (name: string, i: number) => name.trim() || t.sheetTools.noName(i + 1);
  return (
    <div className="sample" role="region" aria-label={label} tabIndex={0}>
      <table>
        <thead>
          <tr>
            <th className="sample-number">{corner}</th>
            {sheet.columns.map((name, i) => (
              <th key={i} scope="col" data-chosen={(chosen !== undefined && name === chosen) || undefined}>
                {onChoose && name.trim() ? (
                  <button type="button" aria-pressed={name === chosen} aria-label={t.sheetTools.split.useColumn(name)} onClick={() => onChoose(name)}>
                    {name}
                  </button>
                ) : (
                  <span>{title(name, i)}</span>
                )}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {sheet.sample.map((row, i) => (
            <tr key={i}>
              <th scope="row" className="sample-number">
                {(i + 2).toLocaleString(t.locale)}
              </th>
              {sheet.columns.map((name, column) => (
                <td key={column} data-chosen={(chosen !== undefined && name === chosen) || undefined} data-number={/^-?[\d.,\s]+%?$/.test(row[column] ?? "") || undefined}>
                  {row[column]}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
