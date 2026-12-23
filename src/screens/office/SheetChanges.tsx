import { Minus, Plus } from "lucide-react";
import { memo, useId, useMemo } from "react";
import { useT } from "../../i18n";
import type { Change, CompareReport } from "../../lib/api";
import { changeCount, differentPart, groupChanges, visibleSpaces, type ChangeFilter } from "./SheetLogic";

const FILTERS: ChangeFilter[] = ["all", "changed", "added", "removed"];

export function ChangeTable({ report, filter, onFilter, isStale }: { report: CompareReport; filter: ChangeFilter; onFilter: (filter: ChangeFilter) => void; isStale: boolean }) {
  const t = useT();
  const c = t.sheetTools.compare;
  const name = useId();
  // New options may leave the chosen kind empty.
  const active = changeCount(report, filter) === 0 ? "all" : filter;
  const groups = useMemo(() => groupChanges(report.changes, active), [report, active]);
  const shown = groups.reduce((sum, group) => sum + group.changes.length, 0);
  const total = changeCount(report, active);
  return (
    <div className="changes" data-stale={isStale || undefined} aria-busy={isStale}>
      {total > 0 ? (
        <div className="change-kinds" role="radiogroup" aria-label={c.filter}>
          {FILTERS.map((kind) => {
            const count = changeCount(report, kind);
            return (
              <label key={kind} data-kind={kind}>
                <input type="radio" name={name} checked={kind === active} disabled={count === 0} onChange={() => onFilter(kind)} />
                <strong>{count.toLocaleString(t.locale)}</strong>
                <span>{c.kinds[kind](count)}</span>
              </label>
            );
          })}
        </div>
      ) : null}
      <OnlyIn label={c.onlyBefore} names={report.onlyBefore} kind="removed" />
      <OnlyIn label={c.onlyAfter} names={report.onlyAfter} kind="added" />
      {total === 0 ? (
        <p className="change-note">{c.onlyNames}</p>
      ) : (
        <>
          {shown === 0 ? null : (
            <table className="change-table">
              <caption className="sr-only">{c.table}</caption>
              <colgroup>
                <col className="col-row" />
                <col className="col-column" />
                <col />
                <col />
              </colgroup>
              <thead>
                <tr>
                  <th scope="col">{c.head.row}</th>
                  <th scope="col">{c.head.column}</th>
                  <th scope="col">{c.before}</th>
                  <th scope="col">{c.after}</th>
                </tr>
              </thead>
              {groups.map((group) => (
                <tbody key={group.sheet}>
                  {groups.length > 1 ? (
                    <tr className="change-sheet">
                      <th colSpan={4} scope="rowgroup">
                        {c.inSheet(group.sheet)}
                      </th>
                    </tr>
                  ) : null}
                  {group.changes.map(({ change, first }, i) => (
                    <ChangeRow key={i} change={change} first={first} />
                  ))}
                </tbody>
              ))}
            </table>
          )}
          {shown < total ? <p className="change-note">{shown === 0 ? c.noneShown : c.shown(shown, total)}</p> : null}
        </>
      )}
    </div>
  );
}

function OnlyIn({ label, names, kind }: { label: string; names: string[]; kind: "added" | "removed" }) {
  const t = useT();
  if (names.length === 0) return null;
  const Icon = kind === "added" ? Plus : Minus;
  return (
    <div className="only-in" data-kind={kind}>
      <Icon size={15} strokeWidth={2.4} aria-hidden />
      <strong>{label}</strong>
      <ul>
        {names.slice(0, 30).map((name) => (
          <li key={name}>{name.replace(": ", " › ")}</li>
        ))}
        {names.length > 30 ? <li>{t.sheetTools.merge.more(names.length - 30)}</li> : null}
      </ul>
    </div>
  );
}

const ChangeRow = memo(function ChangeRow({ change, first }: { change: Change; first: boolean }) {
  const t = useT();
  const c = t.sheetTools.compare;
  const { kind, row, column } = change;
  const number = row.toLocaleString(t.locale);
  if (kind !== "changed") {
    const Icon = kind === "added" ? Plus : Minus;
    return (
      <tr data-kind={kind} data-first>
        <th scope="row" title={kind === "removed" ? c.removedRow(row) : undefined}>
          {number}
        </th>
        <td className="change-column">
          <span className="change-tag">
            <Icon size={13} strokeWidth={2.8} aria-hidden />
            {c.rowKind[kind]}
          </span>
        </td>
        <td colSpan={2} className="change-whole">
          {kind === "added" ? <ins>{change.after}</ins> : <del>{change.before}</del>}
        </td>
      </tr>
    );
  }
  const [before, after] = visibleSpaces(change.before, change.after);
  const parts = differentPart(before, after);
  return (
    <tr data-kind="changed" data-first={first || undefined}>
      <th scope="row">{first ? number : <span className="sr-only">{number}</span>}</th>
      <td className="change-column">{column}</td>
      <td>
        <span className="sr-only">{c.was} </span>
        {before === "" ? <span className="change-empty">{t.sheetTools.empty}</span> : <del>{parts ? <Marked parts={parts.before} /> : before}</del>}
      </td>
      <td>
        <span className="sr-only">{c.is} </span>
        {after === "" ? <span className="change-empty">{t.sheetTools.empty}</span> : <ins>{parts ? <Marked parts={parts.after} /> : after}</ins>}
      </td>
    </tr>
  );
});

const Marked = ({ parts: [start, middle, end] }: { parts: [string, string, string] }) => (
  <>
    {start}
    {middle ? <b>{middle}</b> : null}
    {end}
  </>
);
