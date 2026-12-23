// First half of "Documentos a Excel": boxes over an example become the columns of the table.
import { FilePlus, GripVertical, Plus, Scan, X, ZoomIn, ZoomOut } from "lucide-react";
import { memo, useEffect, useMemo, useRef, useState, type CSSProperties, type Dispatch, type SetStateAction } from "react";
import { AreaEditor } from "../../components/AreaEditor";
import { Button, IconButton } from "../../components/controls";
import { ErrorText } from "../../components/ErrorText";
import { FileName } from "../../components/FileName";
import { FormatBadge } from "../../components/FormatBadge";
import { Menu, MenuItem } from "../../components/Menu";
import { moveItem, SortableArea, useSortableItem } from "../../components/Sortable";
import { useT } from "../../i18n";
import type { Area, ExtractTemplate, FieldKind, FileInfo } from "../../lib/api";
import type { Box } from "../../lib/areas";
import { backend } from "../../lib/backend";
import { columnLetter, fieldKey, fieldsProblem, sameFields, toExtractField, uniqueName, type TaughtField } from "../../lib/learn";
import { useStore } from "../../lib/store";
import { passwordFor } from "../../state/previews";
import { notify } from "../../state/ui";
import { DocumentGate, type Document } from "../pdf/DocumentGate";
import type { Reading } from "./LearnReading";
import { DeleteTemplateDialog, saveTemplate, TemplateNameDialog } from "./LearnTemplates";
import { useViewable } from "./LearnViewable";

const KINDS: FieldKind[] = ["text", "number", "date"];
const RULES = { min: 0.006 };
/** 0 shows the whole page; 1 fills the width. */
const ZOOMS = [0, 1, 1.5, 2, 3];
/** Wait for the hand to rest before reading again. */
const SETTLE = 280;

/** What a field shows for the document on screen. */
interface Seen { area: Area; text: string; note: "learning" | "looking" | "noTextHere" | "notFoundHere" | "learnFailed" | null }

interface TeachProps {
  files: FileInfo[];
  example: FileInfo;
  onExample: (path: string) => void;
  fields: TaughtField[];
  setFields: Dispatch<SetStateAction<TaughtField[]>>;
  reading: Reading;
  templates: ExtractTemplate[];
  template: ExtractTemplate | undefined;
  onTemplate: (id: string | null) => void;
  onUse: (template: ExtractTemplate) => void;
  onAdd: () => void;
  onRead: () => void;
}

export function TeachStage({ files, example, onExample, fields, setFields, reading, templates, template, onTemplate, onUse, onAdd, onRead }: TeachProps) {
  const t = useT();
  const texts = t.learn.extract;
  const view = useViewable(example.path);
  const [page, setPage] = useState(1);
  const [zoom, setZoom] = useState(1);
  const [selected, setSelected] = useState<string | null>(null);
  const row = useStore(reading.store, (rows) => rows[example.path]);
  const stage = useRef<HTMLDivElement>(null);
  const problem = fieldsProblem(fields);

  // Fields marked in another document, or saved in a template, are looked for in this one.
  const borrowed = useMemo(() => fields.filter((field) => field.source !== example.path && field.state !== "reading"), [fields, example.path]);
  const wanted = borrowed.map((field) => field.id + fieldKey(field)).join();
  useEffect(() => {
    if (borrowed.length > 0 && view.state === "ready") reading.read([example.path], borrowed);
  }, [wanted, example.path, view.state, reading]);

  const seen = fields.map((field): Seen => {
    if (field.source === example.path)
      return { area: field.area, text: field.text, note: field.state === "reading" ? "learning" : field.state === "failed" ? "learnFailed" : field.text ? null : "noTextHere" };
    const cell = row?.cells[field.id];
    if (cell?.key === fieldKey(field)) return { area: cell.area ?? field.area, text: cell.text, note: cell.certainty === "missing" ? "notFoundHere" : null };
    return { area: field.area, text: "", note: row?.state === "failed" ? "notFoundHere" : "looking" };
  });

  const learn = useLearning(setFields, texts.defaultName);
  const [previousPath, setPreviousPath] = useState(example.path);
  if (previousPath !== example.path) {
    setPreviousPath(example.path);
    setPage(1);
    setSelected(null);
  }
  function add(box: Box) {
    if (view.state !== "ready") return;
    const field: TaughtField = { id: crypto.randomUUID(), name: "", named: false, kindChosen: false, kind: "text", area: { page, ...box }, anchor: null, source: example.path, text: "", state: "reading" };
    setFields((all) => [...all, field]);
    setSelected(field.id);
    learn(field.id, field.area, view.path, 0);
  }
  function change(index: number, area: Area) {
    if (view.state !== "ready") return;
    const { id } = fields[index];
    setFields((all) => all.map((field) => (field.id === id ? { ...field, area, source: example.path, state: "reading", anchor: null, text: field.source === example.path ? field.text : "" } : field)));
    learn(id, area, view.path, SETTLE);
  }
  function remove(id: string) {
    setFields((all) => all.filter((field) => field.id !== id));
    setSelected(null);
  }
  const patch = (id: string, part: Partial<TaughtField>) => setFields((all) => all.map((field) => (field.id === id ? { ...field, ...part } : field)));

  /** From the list: shows the box even if it is on another page or scrolled away. */
  function reveal(id: string) {
    setSelected(id);
    setPage(seen[fields.findIndex((field) => field.id === id)].area.page);
    requestAnimationFrame(() => stage.current?.querySelector("[data-selected]")?.scrollIntoView({ block: "nearest", inline: "nearest" }));
  }

  return (
    <>
      <div className="tool-split learn-teach">
        <div className="tool-side learn-fields">
          <TemplateBar fields={fields} templates={templates} template={template} onTemplate={onTemplate} onUse={onUse} />
          <section className="learn-columns" aria-labelledby="learn-columns">
            <h2 id="learn-columns">{texts.columns}</h2>
            {fields.length === 0 ? (
              <div className="learn-how">
                <strong>{texts.howTitle}</strong>
                <p>{texts.how}</p>
              </div>
            ) : (
              <SortableArea ids={fields.map((field) => field.id)} layout="list" onMove={(from, to) => setFields((all) => moveItem(all, from, to))}>
                <ol>
                  {fields.map((field, i) => (
                    <FieldRow
                      key={field.id}
                      field={field}
                      letter={columnLetter(i)}
                      seen={seen[i]}
                      elsewhere={seen[i].area.page !== page}
                      selected={field.id === selected}
                      onSelect={() => reveal(field.id)}
                      onPatch={(part) => patch(field.id, part)}
                      onRemove={() => remove(field.id)}
                    />
                  ))}
                </ol>
              </SortableArea>
            )}
            <button type="button" className="learn-ghost" disabled={view.state !== "ready"} onClick={() => add({ x: 0.36, y: 0.46, width: 0.28, height: 0.026 })}>
              <span className="learn-letter">{fields.length === 0 ? "A" : <Plus size={15} aria-hidden />}</span>
              <span>
                {texts.addField}
                <small>{texts.addFieldHint}</small>
              </span>
            </button>
          </section>
          <p className="field-hint">{texts.ownTemplate}</p>
        </div>
        <div className="learn-example">
          <div className="learn-example-bar">
            <FormatBadge format={example.format!} size="s" />
            {files.length > 1 ? (
              <select className="input" aria-label={texts.example} value={example.path} onChange={(event) => onExample(event.target.value)}>
                {files.map((file) => (
                  <option key={file.path} value={file.path}>
                    {file.name}
                  </option>
                ))}
              </select>
            ) : (
              <FileName name={example.name} />
            )}
            <IconButton icon={FilePlus} label={texts.add} onClick={onAdd} />
            <span className="spacer" />
            <IconButton icon={ZoomOut} label={texts.zoomOut} disabled={zoom === 0} onClick={() => setZoom(ZOOMS[ZOOMS.indexOf(zoom) - 1])} />
            <IconButton icon={ZoomIn} label={texts.zoomIn} disabled={zoom === ZOOMS.at(-1)} onClick={() => setZoom(ZOOMS[ZOOMS.indexOf(zoom) + 1])} />
            <IconButton icon={Scan} label={texts.zoomPage} aria-pressed={zoom === 0} onClick={() => setZoom(zoom === 0 ? 1 : 0)} />
          </div>
          {view.state === "loading" ? (
            <p className="muted learn-preparing" role="status">
              {texts.preparing}
            </p>
          ) : view.state === "failed" ? (
            <div className="learn-preparing">
              <ErrorText error={view.error} />
            </div>
          ) : (
            <DocumentGate key={view.path} file={{ ...example, path: view.path }}>
              {(document: Document) => (
                <div ref={stage} className="learn-stage" data-whole={zoom === 0 || undefined} style={{ "--zoom": zoom } as CSSProperties}>
                  <AreaEditor
                    document={document}
                    page={Math.min(page, document.pages)}
                    onPage={setPage}
                    areas={seen.map(({ area }) => area)}
                    selected={fields.findIndex((field) => field.id === selected)}
                    onSelect={(index) => setSelected(index === null ? null : fields[index].id)}
                    onChange={change}
                    onRemove={(index) => remove(fields[index].id)}
                    onDraw={add}
                    rules={RULES}
                    label={(index) => texts.area(fields[index].name || texts.unnamed, seen[index].text)}
                    areaClass="area-learn"
                    backdrop={fields.map((field, i) =>
                      seen[i].area.page === page ? <Tag key={field.id} letter={columnLetter(i)} name={field.name} area={seen[i].area} selected={field.id === selected} busy={field.state === "reading"} /> : null,
                    )}
                  />
                </div>
              )}
            </DocumentGate>
          )}
        </div>
      </div>
      <footer className="action-bar">
        <span className="spacer" />
        <span className="muted run-note">{problem ? texts.problem[problem] : texts.keeps}</span>
        <Button kind="main" className="btn-big" disabled={problem !== null} onClick={onRead}>
          {texts.read(files.length)}
        </Button>
      </footer>
    </>
  );
}

/** Reads each box as soon as it rests. Old answers, and suggestions for what the person already decided, are dropped. */
function useLearning(setFields: Dispatch<SetStateAction<TaughtField[]>>, defaultName: (n: number) => string) {
  const turns = useRef(new Map<string, number>());
  return function learn(id: string, area: Area, path: string, delay: number) {
    window.clearTimeout(turns.current.get(id));
    const turn = window.setTimeout(async () => {
      const answer = await backend.learnField(path, area, passwordFor(path)).then(
        (learned) => ({ ...learned, state: "read" as const }),
        () => ({ text: "", kind: "text" as const, anchor: null, name: null, state: "failed" as const }),
      );
      if (turns.current.get(id) !== turn) return;
      setFields((all) =>
        all.map((field, i) => {
          if (field.id !== id) return field;
          const others = all.filter((other) => other.id !== id).map((other) => other.name);
          return {
            ...field,
            text: answer.text.trim(),
            anchor: answer.anchor,
            state: answer.state,
            kind: field.kindChosen ? field.kind : answer.kind,
            name: field.named ? field.name : uniqueName(answer.name?.trim() || field.name || defaultName(i + 1), others),
          };
        }),
      );
    }, delay);
    turns.current.set(id, turn);
  };
}

/** Name of the column, stuck to its box like the flap of a folder. */
function Tag({ letter, name, area, selected, busy }: { letter: string; name: string; area: Area; selected: boolean; busy: boolean }) {
  const under = area.y < 0.04;
  return (
    <span className="learn-tag" data-under={under || undefined} data-selected-tag={selected || undefined} data-busy={busy || undefined} style={{ left: `${area.x * 100}%`, top: `${(under ? area.y + area.height : area.y) * 100}%` }} aria-hidden>
      <b>{letter}</b>
      {name ? <span>{name}</span> : null}
    </span>
  );
}

interface FieldRowProps { field: TaughtField; letter: string; seen: Seen; elsewhere: boolean; selected: boolean; onSelect: () => void; onPatch: (part: Partial<TaughtField>) => void; onRemove: () => void }
const FieldRow = memo(function FieldRow({ field, letter, seen, elsewhere, selected, onSelect, onPatch, onRemove }: FieldRowProps) {
  const t = useT();
  const texts = t.learn.extract;
  const { itemRef, itemStyle, handle, isDragging } = useSortableItem(field.id);
  const name = field.name || texts.unnamed;
  return (
    <li ref={itemRef} style={itemStyle} className="learn-field" data-chosen={selected || undefined} data-lifted={isDragging || undefined} onClick={onSelect}>
      <button type="button" className="learn-letter" {...handle} aria-label={t.sort.handle(name)}>
        <span>{letter}</span>
        <GripVertical size={15} aria-hidden />
      </button>
      <div className="learn-field-body">
        <input
          className="learn-name"
          aria-label={texts.fieldName(letter)}
          value={field.name}
          placeholder={field.state === "reading" ? "" : texts.unnamed}
          maxLength={60}
          onFocus={onSelect}
          onChange={(event) => onPatch({ name: event.target.value, named: true })}
        />
        <IconButton icon={X} size={15} label={`${t.common.remove}: ${name}`} onClick={(event) => { event.stopPropagation(); onRemove(); }} />
        <span className="learn-value" role="status" data-note={seen.note ?? undefined} title={seen.text || undefined}>
          <span>{seen.note && (seen.note !== "learning" || !seen.text) ? texts[seen.note] : seen.text}</span>
          {elsewhere ? <small>{texts.onPage(seen.area.page)}</small> : null}
        </span>
        <select className="learn-kind" aria-label={texts.fieldKind(name)} value={field.kind} onClick={(event) => event.stopPropagation()} onChange={(event) => onPatch({ kind: event.target.value as FieldKind, kindChosen: true })}>
          {KINDS.map((kind) => (
            <option key={kind} value={kind}>
              {texts.kinds[kind]}
            </option>
          ))}
        </select>
      </div>
    </li>
  );
});

interface TemplateBarProps { fields: TaughtField[]; templates: ExtractTemplate[]; template: ExtractTemplate | undefined; onTemplate: (id: string | null) => void; onUse: (template: ExtractTemplate) => void }
export function TemplateBar({ fields, templates, template, onTemplate, onUse }: TemplateBarProps) {
  const t = useT();
  const texts = t.learn.extract;
  const [dialog, setDialog] = useState<"save" | "rename" | "delete" | null>(null);
  const ready = fieldsProblem(fields) === null;
  const changed = template !== undefined && !sameFields(template, fields);
  const content = () => fields.map(toExtractField);
  async function save(name: string, id: string) {
    if (!(await saveTemplate({ id, name, fields: content() }))) return false;
    onTemplate(id);
    notify(texts.templateSaved(name));
    return true;
  }
  if (fields.length === 0 && templates.length === 0) return null;
  return (
    <div className="learn-template">
      <Menu label={template?.name ?? texts.noTemplate} ariaLabel={`${texts.template}: ${template?.name ?? texts.noTemplate}`}>
        {templates.map((item) => (
          <MenuItem key={item.id} onClick={() => onUse(item)}>
            {item.name}
          </MenuItem>
        ))}
        {template ? (
          <>
            <hr />
            <MenuItem disabled={!ready} onClick={() => setDialog("save")}>{texts.saveTemplateAs}</MenuItem>
            <MenuItem onClick={() => setDialog("rename")}>{texts.renameTemplate}</MenuItem>
            <MenuItem onClick={() => setDialog("delete")}>{texts.deleteTemplate}</MenuItem>
          </>
        ) : null}
      </Menu>
      {template ? (
        <Button disabled={!ready || !changed} onClick={() => void save(template.name, template.id)}>
          {t.common.save}
        </Button>
      ) : (
        <Button disabled={!ready} onClick={() => setDialog("save")}>
          {t.common.save}
        </Button>
      )}
      {dialog === "save" ? <TemplateNameDialog title={texts.saveTemplate} body={texts.saveTemplateBody} initial="" onClose={() => setDialog(null)} onSave={(name) => save(name, crypto.randomUUID())} /> : null}
      {dialog === "rename" && template ? <TemplateNameDialog title={texts.renameTemplate} initial={template.name} onClose={() => setDialog(null)} onSave={(name) => saveTemplate({ ...template, name })} /> : null}
      {dialog === "delete" && template ? <DeleteTemplateDialog template={template} onClose={() => setDialog(null)} onDeleted={() => onTemplate(null)} /> : null}
    </div>
  );
}
