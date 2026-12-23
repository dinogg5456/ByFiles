import { useMemo, useState } from "react";
import { useT } from "../i18n";
import type { ConvertOptions, Profile } from "../lib/api";
import { backend } from "../lib/backend";
import { formatLabel } from "../lib/display";
import { optionProblem, optionsFor, relevantOptions, type OptionKey } from "../lib/options";
import type { CatalogIndex } from "../lib/formats";
import { useCatalog } from "../state/app";
import type { GroupPlan } from "../state/files";
import { profiles } from "../state/resources";
import { notify } from "../state/ui";
import { Button, Field } from "./controls";
import { Dialog } from "./Dialog";
import { OptionsPanel } from "./OptionsPanel";

/** Options that matter to at least one of the sources. */
export function optionKeysFor(sources: readonly string[], to: string, catalog: CatalogIndex): OptionKey[] {
  return [...new Set(sources.flatMap((from) => (catalog.route(from, to) ? optionsFor(from, to, catalog) : [])))];
}

export function SaveProfileDialog({ plan, keys, onClose }: { plan: GroupPlan; keys: OptionKey[]; onClose: () => void }) {
  const t = useT();
  const catalog = useCatalog();
  const [name, setName] = useState("");
  async function save() {
    const profile: Profile = { id: crypto.randomUUID(), name: name.trim(), to: plan.to, options: relevantOptions(plan.options, keys) };
    if (profile.name && (await profiles.change(backend.saveProfile(profile)))) {
      notify(t.convert.profileSaved(profile.name));
      onClose();
    }
  }
  return (
    <Dialog
      title={t.convert.saveProfile}
      onClose={onClose}
      onSubmit={() => void save()}
      footer={
        <>
          <Button onClick={onClose}>{t.common.cancel}</Button>
          <Button kind="main" type="submit" disabled={!name.trim()}>
            {t.common.save}
          </Button>
        </>
      }
    >
      <p>{t.convert.saveProfileBody(formatLabel(plan.to, catalog, t))}</p>
      <div data-autofocus>
        <Field label={t.convert.profileName}>{(ids) => <input {...ids} className="input" value={name} maxLength={60} onChange={(event) => setName(event.target.value)} />}</Field>
      </div>
    </Dialog>
  );
}

export function ProfileEditor({ profile, onClose }: { profile: Profile | null; onClose: () => void }) {
  const t = useT();
  const catalog = useCatalog();
  const [name, setName] = useState(profile?.name ?? "");
  const [to, setTo] = useState(profile?.to ?? "pdf");
  const [options, setOptions] = useState<ConvertOptions>(profile?.options ?? {});
  const keys = useMemo(() => optionKeysFor(catalog.sources.map((format) => format.id), to, catalog), [catalog, to]);
  const ready = name.trim() !== "" && optionProblem(options, keys) === null;
  async function save() {
    if (!ready) return;
    const next: Profile = { id: profile?.id ?? crypto.randomUUID(), name: name.trim(), to, options: relevantOptions(options, keys) };
    if (await profiles.change(backend.saveProfile(next))) onClose();
  }
  return (
    <Dialog
      title={profile ? t.auto.profileEdit : t.auto.profileNew}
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
      <div data-autofocus>
        <Field label={t.common.name}>{(ids) => <input {...ids} className="input" value={name} maxLength={60} onChange={(event) => setName(event.target.value)} />}</Field>
      </div>
      <TargetSelect value={to} targets={catalog.targets.map((format) => format.id)} onChange={setTo} />
      <OptionsPanel keys={keys} options={options} onChange={setOptions} />
    </Dialog>
  );
}

export function TargetSelect({ value, targets, onChange }: { value: string; targets: readonly string[]; onChange: (to: string) => void }) {
  const t = useT();
  const catalog = useCatalog();
  return (
    <Field label={t.auto.to} error={targets.length === 0 ? t.auto.noTarget : null}>
      {(ids) => (
        <select {...ids} className="input" value={value} disabled={targets.length === 0} onChange={(event) => onChange(event.target.value)}>
          {targets.map((id) => (
            <option key={id} value={id}>
              {formatLabel(id, catalog, t)}
            </option>
          ))}
        </select>
      )}
    </Field>
  );
}
