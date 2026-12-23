import { TriangleAlert } from "lucide-react";
import { useState } from "react";
import { Button, Field, Toggle } from "../../components/controls";
import { Dialog } from "../../components/Dialog";
import { useT } from "../../i18n";
import type { FileInfo } from "../../lib/api";
import { backend } from "../../lib/backend";
import { cleanName, uniqueName, type TaughtField } from "../../lib/learn";
import { parentFolder } from "../../lib/paths";
import { currentOutputDir } from "../../state/convert";
import { notifyError } from "../../state/ui";

export interface SavedTable { path: string; rows: number }
interface SaveProps {
  files: FileInfo[];
  /** Documents that could not be read. */
  skipped: number;
  fields: TaughtField[];
  valueOf: (path: string, field: TaughtField) => string;
  pending: number;
  name: string | undefined;
  onClose: () => void;
  onReview: () => void;
  onSaved: (saved: SavedTable) => void;
}
export function SaveTableDialog({ files, skipped, fields, valueOf, pending, name: initial, onClose, onReview, onSaved }: SaveProps) {
  const t = useT();
  const texts = t.learn.extract;
  const [name, setName] = useState(initial ?? texts.defaultFile);
  const [withFile, setWithFile] = useState(true);
  const [saving, setSaving] = useState(false);
  const clean = cleanName(name);
  async function save() {
    if (!clean || saving) return;
    setSaving(true);
    const names = fields.map((field) => field.name.trim());
    const columns = fields.map((field, i) => ({ name: names[i], kind: field.kind }));
    const rows = files.map((file) => fields.map((field) => valueOf(file.path, field)));
    if (withFile) {
      columns.unshift({ name: uniqueName(texts.file, names), kind: "text" });
      rows.forEach((row, i) => row.unshift(files[i].name));
    }
    try {
      const [path] = await backend.saveTable(clean, columns, rows, currentOutputDir() ?? parentFolder(files[0].path));
      onSaved({ path, rows: rows.length });
      onClose();
    } catch (error) {
      notifyError(error);
      setSaving(false);
    }
  }
  return (
    <Dialog
      title={texts.save}
      onClose={onClose}
      onSubmit={() => void save()}
      footer={
        <>
          {pending > 0 ? <Button onClick={onReview}>{texts.reviewFirst}</Button> : <Button onClick={onClose}>{t.common.cancel}</Button>}
          <Button kind="main" type="submit" disabled={!clean || saving}>
            {saving ? texts.saving : pending > 0 ? texts.saveAnyway : t.common.save}
          </Button>
        </>
      }
    >
      {pending > 0 || skipped > 0 ? (
        <div className="learn-warning" role="alert">
          <TriangleAlert size={18} aria-hidden />
          <div>
            {pending > 0 ? <p>{texts.warnPending(pending)}</p> : null}
            {skipped > 0 ? <p>{texts.warnRows(skipped)}</p> : null}
          </div>
        </div>
      ) : null}
      <div data-autofocus>
        <Field label={texts.fileName}>
          {(ids) => (
            <span className="learn-suffix">
              <input {...ids} className="input" value={name} maxLength={120} onChange={(event) => setName(event.target.value)} />
              <span>.xlsx</span>
            </span>
          )}
        </Field>
      </div>
      <div className="toggle-row">
        <span>
          {texts.withFile}
          <small>{texts.withFileHint}</small>
        </span>
        <Toggle label={texts.withFile} checked={withFile} onChange={setWithFile} />
      </div>
      <p className="learn-note">{texts.scanNote}</p>
    </Dialog>
  );
}
