import { ArrowRight, FilePlus, Pencil, Trash2 } from "lucide-react";
import { useState } from "react";
import { Button, IconButton } from "../../components/controls";
import { DropZone } from "../../components/DropZone";
import { useT } from "../../i18n";
import type { ExtractTemplate, FormatInfo } from "../../lib/api";
import { backend, toApiError } from "../../lib/backend";
import { fromTemplate, type TaughtField } from "../../lib/learn";
import { passwordFor } from "../../state/previews";
import { useDocuments } from "./LearnFiles";
import { createReading } from "./LearnReading";
import { ReviewStage } from "./LearnReview";
import { TeachStage } from "./LearnTeach";
import { DeleteTemplateDialog, saveTemplate, TemplateNameDialog, useTemplates } from "./LearnTemplates";

const TEXT_FORMATS = ["pdf", "docx", "doc", "odt", "rtf"];
const readable = (format: FormatInfo) => TEXT_FORMATS.includes(format.id) || (format.family === "image" && format.id !== "svg");
const newReading = () => createReading((path, fields) => backend.extractFields(path, fields, passwordFor(path)), toApiError);

/** Teach it once with an example; it does the rest. */
export default function ExtractData() {
  const t = useT();
  const texts = t.learn.extract;
  const [reading] = useState(newReading);
  const { files, setFiles, pick } = useDocuments({ accepts: readable, title: texts.choose, refused: texts.notReadable });
  const [fields, setFields] = useState<TaughtField[]>([]);
  const [templateId, setTemplateId] = useState<string | null>(null);
  /** With a template there is nothing to teach: straight to the table. */
  const [stage, setStage] = useState<"teach" | "review">("teach");
  const [examplePath, setExamplePath] = useState<string | null>(null);
  const templates = useTemplates();
  const template = templates?.find((item) => item.id === templateId);

  function use(next: ExtractTemplate) {
    setFields(fromTemplate(next, () => crypto.randomUUID()));
    setTemplateId(next.id);
  }
  function startOver() {
    setFields([]);
    setTemplateId(null);
    setStage("teach");
  }
  function goTeach(path: string | null) {
    if (path) setExamplePath(path);
    setStage("teach");
  }
  function remove(paths: string[]) {
    reading.forget(paths);
    setFiles((current) => current.filter((file) => !paths.includes(file.path)));
  }

  if (files.length === 0)
    return (
      <EmptyStage
        fields={fields}
        template={template}
        templates={templates ?? []}
        onPick={pick}
        onUse={(next) => {
          use(next);
          setStage("review");
        }}
        onStartOver={startOver}
      />
    );
  const example = files.find((file) => file.path === examplePath) ?? files[0];
  if (stage === "review" && fields.length > 0)
    return <ReviewStage files={files} fields={fields} reading={reading} template={template} onTemplate={setTemplateId} onAdd={pick} onRemove={remove} onBack={goTeach} />;
  return (
    <TeachStage
      files={files}
      example={example}
      onExample={setExamplePath}
      fields={fields}
      setFields={setFields}
      reading={reading}
      templates={templates ?? []}
      template={template}
      onTemplate={setTemplateId}
      onUse={use}
      onAdd={pick}
      onRead={() => {
        reading.read(files.map((file) => file.path), fields);
        setStage("review");
      }}
    />
  );
}

interface EmptyProps { fields: TaughtField[]; template: ExtractTemplate | undefined; templates: ExtractTemplate[]; onPick: () => void; onUse: (template: ExtractTemplate) => void; onStartOver: () => void }
function EmptyStage({ fields, template, templates, onPick, onUse, onStartOver }: EmptyProps) {
  const t = useT();
  const texts = t.learn.extract;
  const [renaming, setRenaming] = useState<ExtractTemplate | null>(null);
  const [deleting, setDeleting] = useState<ExtractTemplate | null>(null);
  const taught = fields.length > 0;
  const names = new Intl.ListFormat(t.locale).format(fields.map((field) => field.name || texts.unnamed));
  return (
    <>
      <DropZone title={template ? texts.dropTaught(template.name) : taught ? texts.dropMarked : texts.drop} action={texts.choose} icon={FilePlus} formats={taught ? ["pdf", "xlsx", "jpg"] : ["pdf", "docx", "jpg"]} onPick={onPick}>
        <p className="muted learn-drop-hint">{taught ? texts.dropTaughtHint(names) : texts.dropHint}</p>
        {taught ? (
          <Button kind="quiet" onClick={onStartOver}>
            {texts.startOver}
          </Button>
        ) : null}
      </DropZone>
      {!taught && templates.length > 0 ? (
        <section className="learn-saved" aria-labelledby="learn-saved">
          <h2 id="learn-saved">{texts.saved}</h2>
          <ul>
            {templates.map((item) => (
              <li key={item.id}>
                <button type="button" className="learn-saved-use" aria-label={texts.useTemplate(item.name)} onClick={() => onUse(item)}>
                  <span className="learn-saved-name" title={item.name}>
                    {item.name}
                  </span>
                  <small>{new Intl.ListFormat(t.locale, { type: "unit", style: "short" }).format(item.fields.map((field) => field.name))}</small>
                  <ArrowRight size={16} aria-hidden />
                </button>
                <IconButton icon={Pencil} label={texts.renameTemplateOf(item.name)} size={15} onClick={() => setRenaming(item)} />
                <IconButton icon={Trash2} label={texts.deleteTemplateOf(item.name)} size={15} onClick={() => setDeleting(item)} />
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {renaming ? <TemplateNameDialog title={texts.renameTemplate} initial={renaming.name} onClose={() => setRenaming(null)} onSave={(name) => saveTemplate({ ...renaming, name })} /> : null}
      {deleting ? <DeleteTemplateDialog template={deleting} onClose={() => setDeleting(null)} onDeleted={() => {}} /> : null}
    </>
  );
}
