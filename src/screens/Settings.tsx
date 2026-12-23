import { useEffect, useState, type ReactNode } from "react";
import { Logo } from "../components/Brand";
import { Button, Segmented, Stepper, Toggle } from "../components/controls";
import { useT } from "../i18n";
import type { AppInfo, EngineStatus } from "../lib/api";
import { backend, platform } from "../lib/backend";
import { useStore } from "../lib/store";
import { settingsStore, updateSettings } from "../state/settings";
import { notify, notifyError, shortcutsStore } from "../state/ui";

export default function SettingsScreen() {
  const t = useT();
  const settings = useStore(settingsStore);
  const [shell, setShell] = useState<boolean | null>(null);
  const [engines, setEngines] = useState<EngineStatus[] | null>(null);

  useEffect(() => {
    let live = true;
    backend.shellIntegration().then((on) => live && setShell(on), notifyError);
    backend.engines().then((list) => live && setEngines(list), notifyError);
    return () => {
      live = false;
    };
  }, []);

  async function chooseFolder() {
    try {
      const folder = await platform.pickFolder(t.settings.outputDir);
      if (folder) await updateSettings({ outputDir: folder });
    } catch (error) {
      notifyError(error);
    }
  }
  async function changeShell(enabled: boolean) {
    setShell(enabled);
    try {
      await backend.setShellIntegration(enabled);
    } catch (error) {
      setShell(!enabled);
      notifyError(error);
    }
  }

  return (
    <div className="screen settings">
      <h1 className="sr-only">{t.nav.settings}</h1>
      <section>
        <h2>{t.settings.appearance}</h2>
        <div>
          <Setting title={t.settings.theme}>
            <Segmented
              label={t.settings.theme}
              value={settings.theme}
              choices={(["system", "light", "dark"] as const).map((value) => ({ value, label: t.settings.themes[value] }))}
              onChange={(theme) => void updateSettings({ theme })}
            />
          </Setting>
          <Setting title={t.settings.language}>
            <Segmented
              label={t.settings.language}
              value={settings.language}
              choices={[
                { value: "es", label: <span lang="es">Español</span> },
                { value: "en", label: <span lang="en">English</span> },
              ]}
              onChange={(language) => void updateSettings({ language })}
            />
          </Setting>
        </div>
      </section>
      <section>
        <h2>{t.settings.conversion}</h2>
        <div>
          <Setting title={t.settings.outputDir} hint={settings.outputDir ?? t.convert.besideOriginal}>
            {settings.outputDir ? <Button onClick={() => void updateSettings({ outputDir: null })}>{t.settings.useOriginal}</Button> : null}
            <Button onClick={() => void chooseFolder()}>{t.settings.changeFolder}</Button>
          </Setting>
          <Setting title={t.settings.parallelJobs} hint={t.settings.parallelJobsHint}>
            <Stepper label={t.settings.parallelJobs} value={settings.parallelJobs} min={1} max={16} onChange={(parallelJobs) => void updateSettings({ parallelJobs })} />
          </Setting>
          <Setting title={t.settings.openWhenDone} hint={t.settings.openWhenDoneHint}>
            <Toggle label={t.settings.openWhenDone} checked={settings.openWhenDone} onChange={(openWhenDone) => void updateSettings({ openWhenDone })} />
          </Setting>
        </div>
      </section>
      <section>
        <h2>{t.settings.windows}</h2>
        <div>
          <Setting title={t.settings.shell} hint={t.settings.shellHint}>
            <Toggle label={t.settings.shell} checked={shell ?? false} disabled={shell === null} onChange={(enabled) => void changeShell(enabled)} />
          </Setting>
        </div>
      </section>
      <section>
        <h2>{t.settings.engines}</h2>
        <div>
          <p className="muted">{t.settings.enginesHint}</p>
          <ul className="engines">
            {engines?.map((engine) => (
              <li key={engine.id} title={engine.detail} data-off={!engine.available || undefined}>
                <b>{t.settings.engineNames[engine.id]?.[0] ?? engine.label}</b>
                <span className="muted">{t.settings.engineNames[engine.id]?.[1] ?? engine.detail}</span>
                <span className="engine-state">{engine.available ? t.settings.available : t.settings.missing}</span>
              </li>
            ))}
          </ul>
          {engines === null ? <p className="muted">{t.common.loading}</p> : null}
        </div>
      </section>
      <About />
    </div>
  );
}

function About() {
  const t = useT();
  const [info, setInfo] = useState<AppInfo | null>(null);
  useEffect(() => {
    let live = true;
    backend.appInfo().then((value) => live && setInfo(value), notifyError);
    return () => {
      live = false;
    };
  }, []);
  const run = (action: Promise<void>) => void action.catch(notifyError);
  async function copyDiagnostics() {
    await navigator.clipboard.writeText(await backend.diagnostics());
    notify(t.settings.diagnosticsCopied);
  }
  return (
    <section>
      <h2>{t.settings.about}</h2>
      <div>
        <div className="about">
          <Logo />
          <p>
            <strong>ByFiles</strong> {info ? t.settings.version(info.version) : null}
          </p>
          <p>{t.settings.motto}</p>
        </div>
        <div className="about-actions">
          <Button onClick={() => run(backend.openLicenses())}>{t.settings.licenses}</Button>
          <Button onClick={() => shortcutsStore.set(true)}>{t.shortcuts.title}</Button>
          <Button onClick={() => run(backend.openLogs())}>{t.settings.logs}</Button>
          <Button onClick={() => run(copyDiagnostics())}>{t.settings.copyDiagnostics}</Button>
        </div>
        <p className="muted">{t.settings.diagnosticsHint}</p>
      </div>
    </section>
  );
}

function Setting({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <div className="setting">
      <div>
        <h3>{title}</h3>
        {hint ? <p>{hint}</p> : null}
      </div>
      <div className="setting-control">{children}</div>
    </div>
  );
}
