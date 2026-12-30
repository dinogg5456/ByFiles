import { ArrowRight, ExternalLink, FolderOpen, Search, Trash2, TriangleAlert } from "lucide-react";
import { useDeferredValue, useEffect, useState } from "react";
import { Button, IconButton } from "../components/controls";
import { ConfirmDialog } from "../components/Dialog";
import { FileName } from "../components/FileName";
import { FormatBadge } from "../components/FormatBadge";
import { useT, type Dict } from "../i18n";
import type { HistoryItem, OfficeTool, PdfTool } from "../lib/api";
import { backend } from "../lib/backend";
import { formatDuration } from "../lib/display";
import { notifyError, screenStore } from "../state/ui";

const PAGE = 100;

export default function HistoryScreen() {
  const t = useT();
  const [query, setQuery] = useState("");
  const search = useDeferredValue(query.trim());
  const [limit, setLimit] = useState(PAGE);
  const [items, setItems] = useState<HistoryItem[] | null>(null);
  const [clearing, setClearing] = useState(false);

  useEffect(() => {
    let live = true;
    const timer = window.setTimeout(() => backend.history(search, limit).then((list) => live && setItems(list), notifyError), search ? 150 : 0);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [search, limit]);

  async function clear() {
    setClearing(false);
    try {
      await backend.clearHistory();
      setItems([]);
    } catch (error) {
      notifyError(error);
    }
  }
  const nothing = items?.length === 0;
  const days = Map.groupBy(items ?? [], (item) => new Date(item.finishedAt).toDateString());

  return (
    <div className="screen">
      <header className="page-head">
        <h1>{t.history.title}</h1>
        {nothing && !search ? null : (
          <div className="history-tools">
            <label className="search">
              <Search size={16} aria-hidden />
              <input type="search" aria-label={t.history.search} placeholder={t.history.search} value={query} onChange={(event) => setQuery(event.target.value)} />
            </label>
            <Button icon={Trash2} onClick={() => setClearing(true)}>
              {t.history.clear}
            </Button>
          </div>
        )}
      </header>
      {nothing ? (
        <div className="hint-box">
          <span className="dropzone-sheets" aria-hidden>
            {["pdf", "docx", "jpg"].map((format) => (
              <FormatBadge key={format} format={format} size="l" />
            ))}
          </span>
          <p>{search ? t.history.noResults(search) : t.history.empty}</p>
          {search ? null : (
            <Button kind="main" onClick={() => screenStore.set("convert")}>
              {t.history.goConvert}
            </Button>
          )}
        </div>
      ) : null}
      {[...days].map(([day, list]) => (
        <section key={day} className="day">
          <h2>{dayName(new Date(day), t)}</h2>
          <ul className="rows">
            {list.map((item) => (
              <HistoryRow key={item.id} item={item} />
            ))}
          </ul>
        </section>
      ))}
      {items && items.length >= limit ? <Button onClick={() => setLimit(limit + PAGE)}>{t.history.more}</Button> : null}
      {clearing ? <ConfirmDialog title={t.history.clearTitle} body={t.history.clearBody} confirm={t.history.clear} onConfirm={() => void clear()} onClose={() => setClearing(false)} /> : null}
    </div>
  );
}

function dayName(day: Date, t: Dict): string {
  const today = new Date();
  const yesterday = new Date();
  yesterday.setDate(today.getDate() - 1);
  if (day.toDateString() === today.toDateString()) return t.history.today;
  if (day.toDateString() === yesterday.toDateString()) return t.history.yesterday;
  const text = day.toLocaleDateString(t.locale, { weekday: "long", day: "numeric", month: "long", year: day.getFullYear() === today.getFullYear() ? undefined : "numeric" });
  return text.charAt(0).toLocaleUpperCase(t.locale) + text.slice(1);
}

function HistoryRow({ item }: { item: HistoryItem }) {
  const t = useT();
  const output = item.outputs[0];
  const time = new Date(item.finishedAt).toLocaleTimeString(t.locale, { hour: "numeric", minute: "2-digit" });
  return (
    <li className="row">
      <div className="row-main">
        <span className="history-pair">
          <FormatBadge format={item.from} />
          {item.tool ? null : (
            <>
              <ArrowRight size={14} aria-hidden />
              <FormatBadge format={item.to} />
            </>
          )}
        </span>
        <span className="row-text">
          <FileName name={item.name} />
          <small>
            {item.tool ? <span>{t.pdf.names[item.tool as PdfTool["kind"]] ?? t.office.jobs[item.tool as OfficeTool["kind"]] ?? (item.tool === "download" ? t.links.job : undefined) ?? item.tool}</span> : null}
            <span>{time}</span>
            {item.ok ? <span>{t.history.took(formatDuration(item.durationMs, t))}</span> : null}
          </small>
        </span>
        {item.ok ? null : (
          <span className="status status-failed">
            <TriangleAlert size={14} aria-hidden /> {t.errors.title[item.errorCode ?? "failed"]}
          </span>
        )}
        {output ? (
          <span className="row-actions">
            {item.outputs.length === 1 ? <IconButton icon={ExternalLink} label={`${t.jobs.open}: ${item.name}`} onClick={() => void backend.openPath(output).catch(notifyError)} /> : <span className="status">{t.jobs.outputs(item.outputs.length)}</span>}
            <IconButton icon={FolderOpen} label={`${t.jobs.reveal}: ${item.name}`} onClick={() => void backend.revealPath(output).catch(notifyError)} />
          </span>
        ) : null}
      </div>
    </li>
  );
}
