// Saved templates of "Documentos a Excel": the list and its dialogs.
import { useEffect, useState } from "react";
import { Button, Field } from "../../components/controls";
import { ConfirmDialog, Dialog } from "../../components/Dialog";
import { useT } from "../../i18n";
import type { ExtractTemplate } from "../../lib/api";
import { backend } from "../../lib/backend";
import { createStore, useStore } from "../../lib/store";
import { notifyError } from "../../state/ui";

const templatesStore = createStore<ExtractTemplate[] | null>(null);
async function refresh() {
  try {
    templatesStore.set(await backend.extractTemplates());
  } catch (error) {
    notifyError(error);
  }
}
/** null while loading. */
export function useTemplates(): ExtractTemplate[] | null {
  useEffect(() => {
    if (templatesStore.get() === null) void refresh();
  }, []);
  return useStore(templatesStore);
}
/** Runs a change and reloads. False if it failed, with the person already told. */
async function change(action: Promise<void>): Promise<boolean> {
  try {
    await action;
    await refresh();
    return true;
  } catch (error) {
    notifyError(error);
    return false;
  }
}
export const saveTemplate = (template: ExtractTemplate) => change(backend.saveExtractTemplate(template));

interface NameProps { title: string; body?: string; initial: string; onClose: () => void; /** Resolves to false to stay open. */ onSave: (name: string) => Promise<boolean> }
export function TemplateNameDialog({ title, body, initial, onClose, onSave }: NameProps) {
  const t = useT();
  const [name, setName] = useState(initial);
  const [saving, setSaving] = useState(false);
  async function submit() {
    if (!name.trim() || saving) return;
    setSaving(true);
    if (await onSave(name.trim())) onClose();
    else setSaving(false);
  }
  return (
    <Dialog
      title={title}
      onClose={onClose}
      onSubmit={() => void submit()}
      footer={
        <>
          <Button onClick={onClose}>{t.common.cancel}</Button>
          <Button kind="main" type="submit" disabled={!name.trim() || saving}>
            {t.common.save}
          </Button>
        </>
      }
    >
      {body ? <p>{body}</p> : null}
      <div data-autofocus>
        <Field label={t.common.name} hint={t.learn.extract.templateHint}>
          {(ids) => <input {...ids} className="input" value={name} maxLength={60} onChange={(event) => setName(event.target.value)} />}
        </Field>
      </div>
    </Dialog>
  );
}

export function DeleteTemplateDialog({ template, onClose, onDeleted }: { template: ExtractTemplate; onClose: () => void; onDeleted: () => void }) {
  const t = useT();
  return (
    <ConfirmDialog
      title={t.learn.extract.deleteTitle}
      body={t.learn.extract.deleteBody(template.name)}
      confirm={t.common.delete}
      onClose={onClose}
      onConfirm={() => {
        onClose();
        void change(backend.deleteExtractTemplate(template.id)).then((done) => {
          if (done) onDeleted();
        });
      }}
    />
  );
}
