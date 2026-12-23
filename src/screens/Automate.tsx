import { FolderSearch, FolderOpen, Pencil, Plus, Trash2 } from "lucide-react";
import { useMemo, useState } from "react";
import { Button, Field, IconButton, RadioList, Toggle } from "../components/controls";
import { ConfirmDialog, Dialog } from "../components/Dialog";
import { FormatBadge } from "../components/FormatBadge";
import { JobLine } from "../components/JobParts";
import { OptionsPanel } from "../components/OptionsPanel";
import { optionKeysFor, ProfileEditor, TargetSelect } from "../components/ProfileDialogs";
import { useT, type Dict } from "../i18n";
import type { ConvertOptions, Profile, WatchRule } from "../lib/api";
import { backend, platform } from "../lib/backend";
import { formatLabel, languageName } from "../lib/display";
import { optionProblem, relevantOptions } from "../lib/options";
import { fileName } from "../lib/paths";
import { useCatalog } from "../state/app";
import { allJobs, useJobsTick } from "../state/jobs";
import { profiles, watches } from "../state/resources";
import { notifyError } from "../state/ui";

export default function AutomateScreen() {
  const t = useT();
  const catalog = useCatalog();
  const rules = watches.use();
  const saved = profiles.use();
  const [editingRule, setEditingRule] = useState<WatchRule | "new" | null>(null);
  const [deletingRule, setDeletingRule] = useState<WatchRule | null>(null);
  const [editingProfile, setEditingProfile] = useState<Profile | "new" | null>(null);
  const [deletingProfile, setDeletingProfile] = useState<Profile | null>(null);

  return (
    <div className="screen">
      <header className="page-head">
        <div>
          <h1>{t.auto.title}</h1>
          <p>{t.auto.body}</p>
        </div>
        {rules?.length ? (
          <Button kind="main" icon={Plus} onClick={() => setEditingRule("new")}>
            {t.auto.add}
          </Button>
        ) : null}
      </header>
      {rules?.length === 0 ? (
        <div className="hint-box">
          <FolderSearch size={30} strokeWidth={1.5} aria-hidden />
          <p>{t.auto.empty}</p>
          <Button kind="main" icon={Plus} onClick={() => setEditingRule("new")}>
            {t.auto.add}
          </Button>
        </div>
      ) : (
        <ul className="rules">
          {rules?.map((rule) => (
            <li key={rule.id} className="rule" data-off={!rule.enabled || undefined}>
              <Toggle label={t.auto.enable(rule.name)} checked={rule.enabled} onChange={(enabled) => void watches.change(backend.saveWatch({ ...rule, enabled }))} />
              <div>
                <h2>{rule.name}</h2>
                <p className="rule-sentence">
                  {t.auto.sentenceWhen}{" "}
                  {rule.from.length ? rule.from.map((id) => <FormatBadge key={id} format={id} size="s" />) : t.auto.anyFile}
                  {rule.from.length ? <span className="sr-only">{rule.from.map((id) => formatLabel(id, catalog, t)).join(", ")}</span> : null} {t.auto.sentenceIn} <Folder path={rule.folder} />
                  {", "}
                  {t.auto.sentenceTo} <FormatBadge format={rule.to} size="s" /> <b>{formatLabel(rule.to, catalog, t)}</b> {t.auto.sentenceSave} <Folder path={rule.outputDir} />.
                </p>
              </div>
              <span className="row-actions">
                <IconButton icon={Pencil} size={16} label={`${t.common.edit}: ${rule.name}`} onClick={() => setEditingRule(rule)} />
                <IconButton icon={Trash2} size={16} label={`${t.common.delete}: ${rule.name}`} onClick={() => setDeletingRule(rule)} />
              </span>
            </li>
          ))}
        </ul>
      )}
      <RecentJobs />

      <header className="page-head page-head-second">
        <div>
          <h1>{t.auto.profiles}</h1>
          <p>{t.auto.profilesBody}</p>
        </div>
        <Button icon={Plus} onClick={() => setEditingProfile("new")}>
          {t.auto.profileAdd}
        </Button>
      </header>
      {saved?.length === 0 ? <p className="muted">{t.auto.profilesEmpty}</p> : null}
      <ul className="rows">
        {saved?.map((profile) => (
          <li key={profile.id} className="row">
            <div className="row-main">
              <FormatBadge format={profile.to} />
              <span className="row-text">
                <span className="file-name">{profile.name}</span>
                <small>{[formatLabel(profile.to, catalog, t), ...describeOptions(profile.options, t)].join(", ")}</small>
              </span>
              <span className="row-actions">
                <IconButton icon={Pencil} size={16} label={`${t.common.edit}: ${profile.name}`} onClick={() => setEditingProfile(profile)} />
                <IconButton icon={Trash2} size={16} label={`${t.common.delete}: ${profile.name}`} onClick={() => setDeletingProfile(profile)} />
              </span>
            </div>
          </li>
        ))}
      </ul>

      {editingRule ? <WatchEditor rule={editingRule === "new" ? null : editingRule} onClose={() => setEditingRule(null)} /> : null}
      {editingProfile ? <ProfileEditor profile={editingProfile === "new" ? null : editingProfile} onClose={() => setEditingProfile(null)} /> : null}
      {deletingRule ? (
        <ConfirmDialog
          title={t.auto.deleteTitle}
          body={t.auto.deleteBody(deletingRule.name)}
          confirm={t.common.delete}
          onClose={() => setDeletingRule(null)}
          onConfirm={() => {
            void watches.change(backend.deleteWatch(deletingRule.id));
            setDeletingRule(null);
          }}
        />
      ) : null}
      {deletingProfile ? (
        <ConfirmDialog
          title={t.auto.profileDelete}
          body={t.auto.profileDeleteBody(deletingProfile.name)}
          confirm={t.common.delete}
          onClose={() => setDeletingProfile(null)}
          onConfirm={() => {
            void profiles.change(backend.deleteProfile(deletingProfile.id));
            setDeletingProfile(null);
          }}
        />
      ) : null}
    </div>
  );
}

function Folder({ path }: { path: string }) {
  return (
    <button type="button" className="folder-link" title={path} onClick={() => void backend.openPath(path).catch(notifyError)}>
      <FolderOpen size={14} aria-hidden />
      {fileName(path)}
    </button>
  );
}

function RecentJobs() {
  const t = useT();
  useJobsTick();
  const recent = allJobs().filter((job) => job.watchId !== null).slice(-8).reverse();
  return recent.length ? (
    <section className="results">
      <h2>{t.auto.recent}</h2>
      <ul className="rows">
        {recent.map((job) => (
          <JobLine key={job.id} id={job.id} />
        ))}
      </ul>
    </section>
  ) : null;
}

function describeOptions(options: ConvertOptions, t: Dict): string[] {
  const parts: string[] = [];
  if (options.quality != null) parts.push(`${t.options.quality.toLowerCase()} ${options.quality}`);
  if (options.dpi != null) parts.push(t.options.dpiValue(options.dpi));
  if (options.maxWidth != null || options.maxHeight != null) parts.push(`${options.maxWidth ?? "…"} × ${options.maxHeight ?? "…"} px`);
  if (options.audioBitrateKbps != null) parts.push(`${options.audioBitrateKbps} kbps`);
  if (options.videoHeight != null) parts.push(`${options.videoHeight}p`);
  if (options.ocr === "always") parts.push(t.options.ocrAlways.toLowerCase());
  if (options.ocrLanguage) parts.push(languageName(options.ocrLanguage, t).toLowerCase());
  if (options.stripMetadata) parts.push(t.options.stripMetadata.toLowerCase());
  return parts.length ? parts : [t.auto.defaultOptions.toLowerCase()];
}

function WatchEditor({ rule, onClose }: { rule: WatchRule | null; onClose: () => void }) {
  const t = useT();
  const catalog = useCatalog();
  const [draft, setDraft] = useState<WatchRule>(() => rule ?? { id: crypto.randomUUID(), name: "", folder: "", from: [], to: "pdf", options: {}, outputDir: "", enabled: true });
  const [some, setSome] = useState(draft.from.length > 0);
  const set = (change: Partial<WatchRule>) => setDraft((current) => ({ ...current, ...change }));
  const from = some ? draft.from : [];
  const targets = useMemo(() => catalog.targets.map((format) => format.id).filter((to) => from.every((id) => id === to || catalog.route(id, to))), [catalog, from.join()]);
  const to = targets.includes(draft.to) ? draft.to : (targets[0] ?? "");
  const keys = useMemo(() => optionKeysFor(from.length ? from : catalog.sources.map((format) => format.id), to, catalog), [catalog, from.join(), to]);
  const sameFolder = draft.folder !== "" && draft.folder.toLowerCase() === draft.outputDir.toLowerCase();
  const ready = draft.folder !== "" && draft.outputDir !== "" && !sameFolder && to !== "" && (!some || from.length > 0) && optionProblem(draft.options, keys) === null;

  async function save() {
    if (!ready) return;
    const next: WatchRule = { ...draft, name: draft.name.trim() || fileName(draft.folder), from, to, options: relevantOptions(draft.options, keys) };
    if (await watches.change(backend.saveWatch(next))) onClose();
  }
  return (
    <Dialog
      wide
      title={rule ? t.auto.editorEdit : t.auto.editorNew}
      onClose={onClose}
      onSubmit={() => void save()}
      footer={
        <>
          <Button onClick={onClose}>{t.common.cancel}</Button>
          <Button kind="main" type="submit" disabled={!ready}>
            {t.common.save}
          </Button>
        </>
      }
    >
      <div className="form-columns">
        <div>
          <FolderField label={t.auto.folder} value={draft.folder} onChange={(folder) => set({ folder })} />
          <FolderField label={t.auto.outputDir} value={draft.outputDir} error={sameFolder ? t.auto.sameFolder : null} onChange={(outputDir) => set({ outputDir })} />
          <Field label={t.common.name}>
            {(ids) => <input {...ids} className="input" value={draft.name} maxLength={60} placeholder={draft.folder ? fileName(draft.folder) : ""} onChange={(event) => set({ name: event.target.value })} />}
          </Field>
        </div>
        <div>
          <RadioList
            label={t.auto.from}
            value={some ? "some" : "any"}
            choices={[
              { value: "any", label: t.auto.fromAny },
              { value: "some", label: t.auto.fromSome },
            ]}
            onChange={(value) => setSome(value === "some")}
          />
          {some ? (
            <div className="format-checks" role="group" aria-label={t.auto.fromSome}>
              {catalog.sources.map((format) => (
                <label key={format.id}>
                  <input
                    type="checkbox"
                    checked={draft.from.includes(format.id)}
                    onChange={(event) => set({ from: event.target.checked ? [...draft.from, format.id] : draft.from.filter((id) => id !== format.id) })}
                  />
                  <FormatBadge format={format.id} size="s" />
                  <span className="sr-only">{formatLabel(format.id, catalog, t)}</span>
                </label>
              ))}
            </div>
          ) : null}
          <TargetSelect value={to} targets={targets} onChange={(next) => set({ to: next })} />
          <OptionsPanel keys={keys} options={draft.options} onChange={(options) => set({ options })} />
        </div>
      </div>
    </Dialog>
  );
}

function FolderField({ label, value, error, onChange }: { label: string; value: string; error?: string | null; onChange: (folder: string) => void }) {
  const t = useT();
  async function pick() {
    try {
      const folder = await platform.pickFolder(label);
      if (folder) onChange(folder);
    } catch (reason) {
      notifyError(reason);
    }
  }
  return (
    <Field label={label} error={error}>
      {(ids) => (
        <button type="button" {...ids} aria-label={`${label}: ${value || t.common.chooseFolder}`} aria-invalid={undefined} className="input folder-input" onClick={() => void pick()}>
          <FolderOpen size={16} aria-hidden />
          <bdi data-empty={value === "" || undefined}>{value || t.common.chooseFolder}</bdi>
        </button>
      )}
    </Field>
  );
}
