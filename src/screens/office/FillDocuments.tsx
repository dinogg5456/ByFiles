import { ArrowRight, FileText, Link2, Plus, Sheet, TriangleAlert, X, type LucideIcon } from "lucide-react";
import { useMemo, useRef, useState } from "react";
import { Button, Field, IconButton, Segmented, Toggle } from "../../components/controls";
import { ErrorText } from "../../components/ErrorText";
import { FileName } from "../../components/FileName";
import { FormatBadge } from "../../components/FormatBadge";
import { useT } from "../../i18n";
import type { ApiError, FileInfo, SheetInfo, TextStyle } from "../../lib/api";
import { backend, platform, toApiError } from "../../lib/backend";
import { countUses, documentNames, relink, splitExtension, styleValue, suggestLinks, toFillFields, unknownColumns, type Link } from "../../lib/learn";
import { useStore } from "../../lib/store";
import { draggingStore, useIntake } from "../../state/intake";
import { useCatalog } from "../../state/app";
import { notify, notifyError } from "../../state/ui";
import { OutputMenu } from "../OutputMenu";
import { TemplatePaper } from "./LearnPaper";
import { Results, useRuns } from "./Results";

const LIST_FORMATS = ["xlsx", "xls", "ods", "csv"];
const MAX_ROWS = 10_000;
const DATES: TextStyle["date"][] = ["dmy", "mdy", "iso", "long"];

interface Source<T> { file: FileInfo; content: T | null; error: ApiError | null }

/** One file and what the backend says about it. Only the answer for the last file chosen counts. */
function useSource<T>(load: (path: string) => Promise<T>) {
  const [source, setSource] = useState<Source<T> | null>(null);
  const last = useRef(0);
  async function open(file: FileInfo) {
    const turn = ++last.current;
    setSource({ file, content: null, error: null });
    const next = await load(file.path).then(
      (content) => ({ file, content, error: null }),
      (error) => ({ file, content: null, error: toApiError(error) }),
    );
    if (turn === last.current) setSource(next);
  }
  return [source, open] as const;
}

export default function FillDocuments() {
  const t = useT();
  const texts = t.learn.fill;
  const { formats } = useCatalog();
  const [template, openTemplate] = useSource<string[]>((path) => backend.templateText(path));
  const [list, openList] = useSource<SheetInfo[]>((path) => backend.sheetInfo(path));
  const [sheetName, setSheetName] = useState<string | null>(null);
  const [links, setLinks] = useState<Link[]>([]);
  const [linked, setLinked] = useState("");
  const [pattern, setPattern] = useState<string | null>(null);
  const [output, setOutput] = useState<"docx" | "pdf">("docx");
  const [chosenStyle, setStyle] = useState<Partial<TextStyle>>({});
  const { ids, run } = useRuns();

  async function add(paths: string[]) {
    if (paths.length === 0) return;
    try {
      const files = await backend.inspect(paths);
      const word = files.find((file) => file.format === "docx");
      const sheet = files.find((file) => file.format !== null && LIST_FORMATS.includes(file.format));
      if (word) void openTemplate(word);
      if (sheet) {
        setSheetName(null);
        void openList(sheet);
      }
      if (!word && !sheet) notify(files.some((file) => file.format === "doc") ? texts.oldWord : texts.notUsable);
    } catch (error) {
      notifyError(error);
    }
  }
  async function pick(wanted: "template" | "list" | "both") {
    const chosen = wanted === "template" ? ["docx"] : wanted === "list" ? LIST_FORMATS : ["docx", ...LIST_FORMATS];
    try {
      const extensions = chosen.flatMap((id) => formats.get(id)?.extensions ?? []);
      await add(await platform.pickFiles({ title: wanted === "list" ? texts.chooseList : texts.chooseTemplate, multiple: wanted === "both", filter: { name: t.common.supportedFiles, extensions } }));
    } catch (error) {
      notifyError(error);
    }
  }
  useIntake({ add: (paths) => void add(paths), pick: () => void pick(template?.content && !list?.content ? "list" : list?.content && !template?.content ? "template" : "both") });

  const paragraphs = template?.content;
  const sheet = list?.content?.find((item) => item.name === sheetName) ?? list?.content?.find((item) => item.rows > 0) ?? list?.content?.[0];
  const ready = Boolean(paragraphs?.some((text) => text.trim()) && sheet && sheet.columns.some(Boolean));

  // Another template, list or sheet: links that still make sense stay.
  const key = ready ? [template!.file.path, list!.file.path, sheet!.name].join("|") : "";
  if (ready && key !== linked) {
    setLinked(key);
    setLinks(relink(links, paragraphs!, sheet!.columns));
  }

  const sources = {
    template: <SourceCard icon={FileText} format="docx" title={texts.template} hint={texts.templateHint} action={texts.chooseTemplate} source={template} problem={paragraphs && !paragraphs.some((text) => text.trim()) ? texts.noText : null} compact={ready} onPick={() => void pick("template")} />,
    list: (
      <SourceCard
        icon={Sheet}
        format={list?.file.format ?? "xlsx"}
        title={texts.list}
        hint={texts.listHint}
        action={texts.chooseList}
        source={list}
        detail={sheet ? texts.rows(sheet.rows) : undefined}
        problem={list?.content && !sheet?.columns.some(Boolean) ? texts.noRows : null}
        compact={ready}
        onPick={() => void pick("list")}
      />
    ),
  };
  if (!ready)
    return (
      <>
        <Results ids={ids} />
        <div className="fill fill-empty">
          {sources.template}
          <ArrowRight size={26} aria-hidden />
          {sources.list}
        </div>
      </>
    );
  return (
    <Workspace
      key={linked}
      results={<Results ids={ids} />}
      sources={
        <div className="fill-sources">
          {sources.template}
          {sources.list}
          {list!.content!.length > 1 ? (
            <select className="input" aria-label={texts.sheet} value={sheet!.name} onChange={(event) => setSheetName(event.target.value)}>
              {list!.content!.map((item) => (
                <option key={item.name} value={item.name}>
                  {item.name} ({texts.rows(item.rows)})
                </option>
              ))}
            </select>
          ) : null}
        </div>
      }
      paragraphs={paragraphs!}
      sheet={sheet!}
      stem={splitExtension(template!.file.name)[0]}
      links={links}
      setLinks={setLinks}
      pattern={pattern}
      setPattern={setPattern}
      output={output}
      setOutput={setOutput}
      style={{ date: chosenStyle.date ?? (t.locale === "en" ? "mdy" : "dmy"), decimalComma: chosenStyle.decimalComma ?? t.locale !== "en" }}
      setStyle={(change) => setStyle({ ...chosenStyle, ...change })}
      onRun={(namePattern, style) => void run({ kind: "fillTemplate", list: list!.file.path, sheet: sheet!.name, fields: toFillFields(links), namePattern, output, style }, [[template!.file.path]])}
    />
  );
}

interface SourceCardProps {
  icon: LucideIcon;
  format: string;
  title: string;
  hint: string;
  action: string;
  source: Source<unknown> | null;
  detail?: string;
  problem: string | null;
  compact: boolean;
  onPick: () => void;
}
function SourceCard({ icon, format, title, hint, action, source, detail, problem, compact, onPick }: SourceCardProps) {
  const t = useT();
  const texts = t.learn.fill;
  const dragging = useStore(draggingStore, (count) => count > 0);
  const loading = source !== null && source.content === null && source.error === null;
  if (compact && source)
    return (
      <div className="fill-source">
        <FormatBadge format={format} size="s" />
        <span className="fill-source-name">
          <FileName name={source.file.name} />
          {detail ? <small>{detail}</small> : null}
        </span>
        <Button kind="quiet" aria-label={texts.change(title)} onClick={onPick}>
          {texts.changeShort}
        </Button>
      </div>
    );
  return (
    <section className="fill-slot" aria-label={title} data-dragging={dragging || undefined} data-full={(source?.content && !problem) || undefined}>
      <FormatBadge format={format} size="l" />
      <h3>{title}</h3>
      <div className="fill-slot-state" role="status">
        {source === null ? (
          <p className="muted">{hint}</p>
        ) : (
          <>
            <FileName name={source.file.name} />
            {loading ? <p className="muted">{t.common.loading}</p> : source.error ? <ErrorText error={source.error} /> : problem ? <p className="field-error">{problem}</p> : <p className="muted">{detail}</p>}
          </>
        )}
      </div>
      <Button kind={source?.content && !problem ? "plain" : "main"} icon={icon} aria-label={source ? texts.change(title) : undefined} onClick={onPick}>
        {source ? texts.changeShort : action}
      </Button>
    </section>
  );
}

interface WorkspaceProps {
  results: React.ReactNode;
  sources: React.ReactNode;
  paragraphs: string[];
  sheet: SheetInfo;
  stem: string;
  links: Link[];
  setLinks: React.Dispatch<React.SetStateAction<Link[]>>;
  /** null follows the documents. */
  pattern: string | null;
  setPattern: (pattern: string) => void;
  output: "docx" | "pdf";
  setOutput: (output: "docx" | "pdf") => void;
  style: TextStyle;
  setStyle: (change: Partial<TextStyle>) => void;
  onRun: (pattern: string, style: TextStyle) => void;
}
function Workspace({ results, sources, paragraphs, sheet, stem, links, setLinks, pattern, setPattern, output, setOutput, style, setStyle, onRun }: WorkspaceProps) {
  const t = useT();
  const texts = t.learn.fill;
  const input = useRef<HTMLInputElement>(null);
  const columns = sheet.columns;
  const named = columns.filter(Boolean);
  const { date, decimalComma } = style;
  const sample = useMemo(() => sheet.sample.map((row) => columns.map((_, i) => styleValue(row[i] ?? "", { date, decimalComma }))), [sheet, columns, date, decimalComma]);
  const suggested = useMemo(() => suggestLinks(paragraphs, columns, sheet.sample, links), [paragraphs, columns, sheet, links]);
  const namePattern = pattern ?? `${stem} {${links.find((link) => link.column)?.column ?? named[0]}}`;
  const names = documentNames(namePattern, stem, columns, sample.slice(0, 3), sheet.rows);
  const unknown = unknownColumns(namePattern, columns);
  const fields = toFillFields(links);
  const orphans = links.filter((link) => link.mark && link.column === null).length;
  const problem = sheet.rows === 0 ? texts.noRows : sheet.rows > MAX_ROWS ? texts.tooMany : fields.length === 0 ? texts.needField : null;

  const setLink = (index: number, change: Partial<Link>) => setLinks((all) => all.map((link, i) => (i === index ? { ...link, ...change } : link)));
  const unlink = (index: number) => setLinks((all) => all.filter((_, i) => i !== index));
  function insert(column: string) {
    const element = input.current!;
    const [start, end] = document.activeElement === element ? [element.selectionStart!, element.selectionEnd!] : [namePattern.length, namePattern.length];
    const gap = start > 0 && !/[\s_-]/.test(namePattern[start - 1]) ? " " : "";
    const text = `${gap}{${column}}`;
    setPattern(namePattern.slice(0, start) + text + namePattern.slice(end));
    requestAnimationFrame(() => {
      element.focus();
      element.setSelectionRange(start + text.length, start + text.length);
    });
  }

  return (
    <>
      {results}
      <div className="tool-split fill">
        <div className="tool-side fill-side">
          {sources}
          <section aria-labelledby="fill-fields">
            <h2 id="fill-fields">{texts.fields}</h2>
            {fields.length === 0 || links.length === 0 ? <p className="muted fill-how">{texts.how}</p> : null}
            {suggested.length > 0 ? (
              <div className="fill-found">
                <p>{texts.found(suggested.length)}</p>
                <Button icon={Link2} onClick={() => setLinks((all) => [...all, ...suggested])}>
                  {texts.linkAll(suggested.length)}
                </Button>
              </div>
            ) : null}
            <ul className="fill-links">
              {links.map((link, i) => (
                <LinkRow key={link.mark ? link.find : i} link={link} index={i} columns={named} paragraphs={paragraphs} onChange={(change) => setLink(i, change)} onRemove={() => unlink(i)} />
              ))}
            </ul>
            <Button kind="quiet" icon={Plus} onClick={() => setLinks((all) => [...all, { find: "", column: null, mark: false }])}>
              {texts.add}
            </Button>
          </section>
          <section className="fill-files" aria-labelledby="fill-files">
            <h2 id="fill-files">{texts.files}</h2>
            <Field label={texts.namePattern} error={unknown.length > 0 ? texts.unknown(new Intl.ListFormat(t.locale, { type: "disjunction" }).format(unknown.map((name) => `“${name}”`))) : null}>
              {(ids) => <input {...ids} ref={input} className="input" value={namePattern} maxLength={200} spellCheck={false} onChange={(event) => setPattern(event.target.value)} />}
            </Field>
            <div className="fill-chips">
              {named.map((column) => (
                <button key={column} type="button" aria-label={texts.insert(column)} onMouseDown={(event) => event.preventDefault()} onClick={() => insert(column)}>
                  {column}
                </button>
              ))}
            </div>
            <div className="fill-names">
              <span className="muted">{texts.names}</span>
              <ul>
                {names.map((name, i) => (
                  <li key={i}>
                    <FormatBadge format={output} size="s" />
                    <FileName name={`${name}.${output}`} />
                  </li>
                ))}
              </ul>
            </div>
            <Segmented
              label={texts.output}
              value={output}
              choices={[
                { value: "docx", label: "Word" },
                { value: "pdf", label: "PDF" },
              ]}
              onChange={setOutput}
            />
            <Field label={texts.dates}>
              {(ids) => (
                <select {...ids} className="input" value={style.date} onChange={(event) => setStyle({ date: event.target.value as TextStyle["date"] })}>
                  {DATES.map((date) => (
                    <option key={date} value={date}>
                      {date === "long" ? styleValue("2026-12-31", { date, decimalComma: style.decimalComma }) : texts.dateStyles[date]}
                    </option>
                  ))}
                </select>
              )}
            </Field>
            <div className="toggle-row">
              <span>
                {texts.decimalComma}
                <small>{texts.decimalExample(style.decimalComma)}</small>
              </span>
              <Toggle label={texts.decimalComma} checked={style.decimalComma} onChange={(decimalComma) => setStyle({ decimalComma })} />
            </div>
          </section>
        </div>
        <TemplatePaper paragraphs={paragraphs} columns={columns} sample={sample} rows={sheet.rows} links={links} onLink={setLink} onAdd={(link) => setLinks((all) => [...all, link])} onUnlink={unlink} />
      </div>
      <footer className="action-bar">
        <OutputMenu />
        <span className="spacer" />
        <span className="muted run-note">{problem ?? (orphans > 0 ? texts.marksLeft(orphans) : t.pdf.keepsOriginal)}</span>
        <Button kind="main" className="btn-big" disabled={problem !== null} onClick={() => onRun(namePattern.trim(), style)}>
          {texts.create(sheet.rows)}
        </Button>
      </footer>
    </>
  );
}

function LinkRow({ link, index, columns, paragraphs, onChange, onRemove }: { link: Link; index: number; columns: string[]; paragraphs: string[]; onChange: (change: Partial<Link>) => void; onRemove: () => void }) {
  const t = useT();
  const texts = t.learn.fill;
  const { count, inside } = useMemo(() => countUses(link.find, paragraphs), [link.find, paragraphs]);
  const warning = link.find === "" ? null : count === 0 ? texts.notThere : link.mark ? (link.column === null ? texts.noColumn : null) : inside ? texts.inside(inside) : link.find.length < 3 ? texts.short : null;
  return (
    <li className="fill-link">
      <div className="fill-link-find">
        {link.mark ? (
          <code title={link.find}>{link.find}</code>
        ) : (
          <input className="input" aria-label={texts.textLabel(index + 1)} placeholder={texts.textPlaceholder} value={link.find} autoFocus={link.find === ""} spellCheck={false} onChange={(event) => onChange({ find: event.target.value })} />
        )}
        <small>{count > 0 ? texts.times(count) : null}</small>
        {link.mark ? null : <IconButton icon={X} size={15} label={texts.unlink(link.find || texts.textLabel(index + 1))} onClick={onRemove} />}
      </div>
      <select className="input" aria-label={texts.columnFor(link.find || texts.textLabel(index + 1))} data-none={!link.column || undefined} value={link.column ?? "\0"} onChange={(event) => onChange({ column: event.target.value })}>
        {link.column === null ? (
          <option value={"\0"} disabled>
            {texts.chooseColumn}
          </option>
        ) : null}
        {columns.map((column) => (
          <option key={column} value={column}>
            {column}
          </option>
        ))}
        {link.mark ? <option value="">{texts.leave}</option> : null}
      </select>
      {warning ? (
        <p className="fill-warning">
          <TriangleAlert size={14} aria-hidden />
          {warning}
        </p>
      ) : null}
    </li>
  );
}
