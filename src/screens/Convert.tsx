import { ArrowRight, Check, Eye, FilePlus, FolderPlus, ListX, SlidersHorizontal, Star, Trash2, TriangleAlert, X } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useState, type CSSProperties } from "react";
import { Blade } from "../components/Brand";
import { Button, IconButton } from "../components/controls";
import { FormatBadge } from "../components/FormatBadge";
import { Menu, MenuItem } from "../components/Menu";
import { OptionsPanel } from "../components/OptionsPanel";
import { PreviewPane } from "../components/PreviewPane";
import { SaveProfileDialog } from "../components/ProfileDialogs";
import { Sheet } from "../components/Sheet";
import { TargetDialog, TargetStrip } from "../components/Targets";
import { useT } from "../i18n";
import { backend, platform } from "../lib/backend";
import { formatBytes, formatLabel } from "../lib/display";
import { formatLook } from "../lib/formats";
import { optionProblem, optionsFor } from "../lib/options";
import { useStore } from "../lib/store";
import { useCatalog } from "../state/app";
import * as convert from "../state/convert";
import { groupEntries, measure, type Entry, type Group, type Progress } from "../state/files";
import { useIntake } from "../state/intake";
import { getJob, useJobsTick } from "../state/jobs";
import { profiles } from "../state/resources";
import { notifyError } from "../state/ui";
import { ConvertEmpty } from "./ConvertEmpty";
import { OutputMenu } from "./OutputMenu";
import { QueueRow } from "./QueueRow";

const DOCKED = 1160;

export default function ConvertScreen() {
  const t = useT();
  const entries = useStore(convert.queueStore, (queue) => queue.entries);
  async function pick() {
    try {
      await convert.addPaths(await platform.pickFiles({ title: t.common.chooseFiles, multiple: true }));
    } catch (error) {
      notifyError(error);
    }
  }
  useIntake({ add: (paths) => void convert.addPaths(paths), pick: () => void pick() });
  return entries.length === 0 ? (
    <>
      <Rejected />
      <ConvertEmpty onPick={pick} />
    </>
  ) : (
    <Workbench onPick={pick} />
  );
}

export async function pickFolder(title: string) {
  try {
    const folder = await platform.pickFolder(title);
    if (folder) await convert.addPaths([folder]);
  } catch (error) {
    notifyError(error);
  }
}

function Workbench({ onPick }: { onPick: () => void }) {
  const t = useT();
  const catalog = useCatalog();
  const { entries, plans, selected } = useStore(convert.queueStore);
  useJobsTick();
  const groups = useMemo(() => groupEntries(entries), [entries]);
  const group = groups.find((item) => item.format === selected) ?? groups[0];
  const plan = plans[group.format];
  const progress = measure(group.entries, getJob);
  const keys = optionsFor(group.format, plan.to, catalog);
  const [aside, setAside] = useState<"options" | "preview" | null>(() => (window.innerWidth >= DOCKED ? "preview" : null));
  const [picking, setPicking] = useState(false);
  const [saving, setSaving] = useState(false);
  const [shownId, setShownId] = useState<string | null>(null);
  const shown = group.entries.find((entry) => entry.id === shownId) ?? group.entries[0];
  const from = formatLabel(group.format, catalog, t);
  const to = formatLabel(plan.to, catalog, t);
  const route = catalog.route(group.format, plan.to);
  const running = progress.active > 0;
  const allDone = progress.done === progress.total;
  const percent = Math.floor(progress.fraction * 100);
  const toggleAside = (panel: "options" | "preview") => setAside(aside === panel ? null : panel);
  // Stable, so that a progress tick does not render every row.
  const show = useCallback((id: string) => {
    setShownId(id);
    setAside("preview");
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.ctrlKey && event.key === "Enter") void convert.start();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div className="convert">
      <div className="convert-columns">
        <div className="convert-main">
          <Rejected />
          {groups.length > 1 ? <GroupTabs groups={groups} selected={group.format} /> : null}
          <div className="sentence" data-running={running || undefined}>
            <Sheet side="from" format={group.format} note={`${t.common.files(group.entries.length)}, ${formatBytes(group.bytes, t)}`} />
            <button
              type="button"
              className="go"
              data-done={allDone || undefined}
              style={{ "--c": formatLook(plan.to).color, "--on": formatLook(plan.to).ink } as CSSProperties}
              aria-label={running ? t.convert.groupRunning(percent) : allDone ? t.convert.groupDone : t.convert.startGroup(from, to)}
              title={running ? t.convert.groupRunning(percent) : allDone ? t.convert.groupDone : t.convert.startGroup(from, to)}
              disabled={running || progress.pending === 0 || optionProblem(plan.options, keys) !== null}
              onClick={() => void convert.start(group.format)}
            >
              <Blade progress={allDone ? 1 : running ? Math.max(0.04, progress.fraction) : undefined}>{running ? null : allDone ? <Check className="go-done" strokeWidth={3} aria-hidden /> : <ArrowRight strokeWidth={2.6} aria-hidden />}</Blade>
            </button>
            <Sheet
              side="to"
              format={plan.to}
              note={route ? t.fidelity[route.fidelity] : ""}
              progress={running ? progress.fraction : undefined}
              clickLabel={t.convert.changeTarget}
              onClick={() => setPicking(true)}
            />
          </div>
          <div className="target-bar">
            <TargetStrip from={group.format} value={plan.to} onChange={(next) => convert.changePlan(group.format, { to: next })} onMore={() => setPicking(true)} />
            <div className="target-tools">
              <ProfileMenu from={group.format} onSave={() => setSaving(true)} />
              <Button icon={SlidersHorizontal} aria-pressed={aside === "options"} onClick={() => toggleAside("options")}>
                {t.convert.options}
              </Button>
              <Button icon={Eye} aria-label={t.convert.preview} title={t.convert.preview} aria-pressed={aside === "preview"} onClick={() => toggleAside("preview")}>
                <span className="tool-label">{t.convert.preview}</span>
              </Button>
            </div>
          </div>
          <Queue group={group} progress={progress} to={plan.to} shownId={aside === "preview" ? shown.id : null} onShow={show} onPick={onPick} />
        </div>
        {aside ? (
          <aside className="convert-aside" aria-label={aside === "options" ? t.convert.options : t.convert.preview}>
            <header>
              <h2>{aside === "options" ? t.convert.pair(from, to) : t.convert.preview}</h2>
              <IconButton icon={X} label={t.common.close} onClick={() => setAside(null)} />
            </header>
            {aside === "options" ? (
              <OptionsPanel key={group.format} keys={keys} options={plan.options} onChange={(options) => convert.changePlan(group.format, { options })} />
            ) : (
              <PreviewPane key={shown.id} file={shown.file} jobId={shown.jobId} />
            )}
          </aside>
        ) : null}
      </div>
      <ConvertFooter />
      {picking ? (
        <TargetDialog
          title={t.convert.allFormatsTitle(from)}
          targets={catalog.routesFrom(group.format)}
          value={plan.to}
          onClose={() => setPicking(false)}
          onPick={(next) => {
            convert.changePlan(group.format, { to: next });
            setPicking(false);
          }}
        />
      ) : null}
      {saving ? <SaveProfileDialog plan={plan} keys={keys} onClose={() => setSaving(false)} /> : null}
    </div>
  );
}

function GroupTabs({ groups, selected }: { groups: Group[]; selected: string }) {
  const t = useT();
  const catalog = useCatalog();
  const plans = useStore(convert.queueStore, (queue) => queue.plans);
  return (
    <div className="group-tabs" role="group" aria-label={t.convert.groups} onWheel={(event) => (event.currentTarget.scrollLeft += event.deltaY)}>
      {groups.map((group) => {
        const { to } = plans[group.format];
        const progress = measure(group.entries, getJob);
        const done = progress.done === progress.total;
        return (
          <button
            key={group.format}
            type="button"
            aria-pressed={group.format === selected}
            data-failed={(progress.failed > 0 && progress.active === 0) || undefined}
            aria-label={t.convert.groupTab(formatLabel(group.format, catalog, t), formatLabel(to, catalog, t), t.common.files(group.entries.length))}
            onClick={() => convert.selectGroup(group.format)}
          >
            <FormatBadge format={group.format} size="s" />
            <ArrowRight size={13} aria-hidden />
            <FormatBadge format={to} size="s" />
            <b>{done ? <Check size={14} strokeWidth={3} aria-hidden /> : group.entries.length}</b>
            <span className="tab-progress" style={{ transform: `scaleX(${progress.active ? progress.fraction : 0})` } as CSSProperties} />
          </button>
        );
      })}
    </div>
  );
}

function ProfileMenu({ from, onSave }: { from: string; onSave: () => void }) {
  const t = useT();
  const catalog = useCatalog();
  const usable = profiles.use()?.filter((profile) => catalog.route(from, profile.to));
  return (
    <Menu label={<span className="tool-label">{t.convert.profiles}</span>} ariaLabel={t.convert.profiles} icon={Star} align="end">
      {usable?.length ? (
        usable.map((profile) => (
          <MenuItem key={profile.id} onClick={() => convert.changePlan(from, { to: profile.to, options: profile.options })}>
            <FormatBadge format={profile.to} size="s" />
            {profile.name}
          </MenuItem>
        ))
      ) : (
        <p>{t.convert.profilesEmpty}</p>
      )}
      <hr />
      <MenuItem icon={Star} onClick={onSave}>
        {t.convert.saveProfile}
      </MenuItem>
    </Menu>
  );
}

interface QueueProps { group: Group; progress: Progress; to: string; shownId: string | null; onShow: (id: string) => void; onPick: () => void }
function Queue({ group, progress, to, shownId, onShow, onPick }: QueueProps) {
  const t = useT();
  const checking = useStore(convert.inspectingStore);
  return (
    <section className="queue" aria-label={t.convert.queue}>
      <header>
        <h2>{t.convert.queue}</h2>
        {checking ? <span className="muted">{t.convert.inspecting}</span> : null}
        <span className="spacer" />
        {progress.done > 0 && progress.active === 0 ? (
          <Button kind="quiet" icon={ListX} onClick={() => void convert.clearFinished()}>
            {t.convert.clearFinished}
          </Button>
        ) : null}
        <IconButton icon={FilePlus} label={`${t.convert.addFiles} (Ctrl+O)`} onClick={onPick} />
        <IconButton icon={FolderPlus} label={t.convert.addFolder} onClick={() => void pickFolder(t.convert.addFolder)} />
        <IconButton icon={Trash2} label={t.convert.clearAll} onClick={convert.clearQueue} />
      </header>
      <Rows entries={group.entries} to={to} shownId={shownId} onShow={onShow} />
    </section>
  );
}

const Rows = memo(function Rows({ entries, to, shownId, onShow }: { entries: Entry[]; to: string; shownId: string | null; onShow: (id: string) => void }) {
  return (
    <ul className="rows">
      {entries.map((entry) => (
        <QueueRow key={entry.id} entry={entry} to={to} shown={entry.id === shownId} onShow={onShow} />
      ))}
    </ul>
  );
});

function Rejected() {
  const t = useT();
  const rejected = useStore(convert.queueStore, (queue) => queue.rejected);
  if (rejected.length === 0) return null;
  return (
    <div className="banner" role="status">
      <TriangleAlert size={17} aria-hidden />
      <p>
        <b>{t.convert.rejected(rejected.length)}:</b> {rejected.slice(0, 3).map((file) => file.name).join(", ")}
        {rejected.length > 3 ? "…" : ""}
      </p>
      <IconButton icon={X} label={t.convert.dismiss} onClick={convert.dismissRejected} />
    </div>
  );
}

function ConvertFooter() {
  const t = useT();
  const catalog = useCatalog();
  useJobsTick();
  const { entries, plans } = useStore(convert.queueStore);
  const progress = measure(entries, getJob);
  const invalid = groupEntries(entries).some(({ format }) => {
    const plan = plans[format];
    return optionProblem(plan.options, optionsFor(format, plan.to, catalog)) !== null;
  });
  const outputs = progress.done > 0 ? entries.findLast((entry) => getJob(entry.jobId)?.state === "done") : undefined;
  const lastOutput = getJob(outputs?.jobId ?? null)?.outputs[0];
  return (
    <footer className="action-bar">
      {progress.pending > 0 || progress.active > 0 ? <OutputMenu /> : <strong className="finished">{t.convert.finished(progress.done, progress.failed)}</strong>}
      <span className="spacer" />
      {invalid && progress.pending > 0 ? <span className="field-error">{t.convert.fixOptions}</span> : null}
      {progress.active > 0 ? (
        <>
          <span className="overall">
            {t.convert.working(progress.done, progress.done + progress.active + progress.failed)}
            <span className="overall-track">
              <span style={{ transform: `scaleX(${progress.fraction})` }} />
            </span>
          </span>
          <Button onClick={convert.cancelAll}>{t.convert.cancelAll}</Button>
        </>
      ) : null}
      {progress.pending > 0 ? (
        <Button kind="main" className="btn-big" disabled={invalid} title="Ctrl+Enter" onClick={() => void convert.start()}>
          {t.convert.start(progress.pending)}
        </Button>
      ) : progress.active === 0 ? (
        <>
          {lastOutput ? <Button onClick={() => void backend.revealPath(lastOutput).catch(notifyError)}>{t.jobs.openFolder}</Button> : null}
          <Button kind="main" className="btn-big" onClick={convert.clearQueue}>
            {t.convert.startOver}
          </Button>
        </>
      ) : null}
    </footer>
  );
}
