import { Activity, lazy, Suspense, useEffect, useState, type ComponentType, type LazyExoticComponent } from "react";
import { Button } from "./components/controls";
import { ErrorText } from "./components/ErrorText";
import { DropOverlay, LiveRegion, Notices } from "./components/Overlays";
import { ShortcutsDialog } from "./components/Shortcuts";
import { SCREENS, TitleBar } from "./components/TitleBar";
import { useT } from "./i18n";
import { toApiError } from "./lib/backend";
import { useStore } from "./lib/store";
import ConvertScreen from "./screens/Convert";
import { bootStore, startApp } from "./state/app";
import { pickForScreen } from "./state/intake";
import { screenStore, shortcutsStore, type ScreenId } from "./state/ui";

const VIEWS: Record<ScreenId, ComponentType | LazyExoticComponent<ComponentType>> = {
  convert: ConvertScreen,
  office: lazy(() => import("./screens/Office")),
  pdf: lazy(() => import("./screens/PdfTools")),
  ocr: lazy(() => import("./screens/Ocr")),
  download: lazy(() => import("./screens/Download")),
  auto: lazy(() => import("./screens/Automate")),
  history: lazy(() => import("./screens/History")),
  settings: lazy(() => import("./screens/Settings")),
};
/** Hidden, these keep half-finished work. The others load fresh data each time. */
const KEPT: readonly ScreenId[] = ["convert", "office", "pdf", "ocr", "download"];

function onKeyDown(event: KeyboardEvent) {
  if (event.altKey || document.querySelector("dialog[open]")) return;
  const typing = event.target instanceof HTMLElement && event.target.matches("input, select, textarea");
  if (event.key === "F1" || (event.key === "?" && !typing)) {
    event.preventDefault();
    shortcutsStore.set(true);
    return;
  }
  if (!event.ctrlKey || event.shiftKey) return;
  if (event.key.toLowerCase() === "o") {
    event.preventDefault();
    pickForScreen();
  } else if (SCREENS[Number(event.key) - 1]) {
    event.preventDefault();
    screenStore.set(SCREENS[Number(event.key) - 1]);
  }
}

export function App() {
  const boot = useStore(bootStore);
  useEffect(() => {
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
  return (
    <div className="shell">
      <TitleBar />
      <main className="ground">
        {boot.state === "ready" ? <Screens /> : boot.state === "failed" ? <BootFailed error={boot.error} /> : null}
        <DropOverlay />
      </main>
      <ShortcutsDialog />
      <Notices />
      <LiveRegion />
    </div>
  );
}

function Screens() {
  const screen = useStore(screenStore);
  const [visited, setVisited] = useState<ScreenId[]>([screen]);
  if (!visited.includes(screen)) setVisited([...visited, screen]);
  return visited
    .filter((id) => id === screen || KEPT.includes(id))
    .map((id) => {
      const View = VIEWS[id];
      return (
        <Activity key={id} mode={id === screen ? "visible" : "hidden"}>
          <Suspense>
            <View />
          </Suspense>
        </Activity>
      );
    });
}

function BootFailed({ error }: { error: unknown }) {
  const t = useT();
  return (
    <div className="screen">
      <h1>{t.boot.failed}</h1>
      <p>{t.boot.hint}</p>
      <ErrorText error={toApiError(error)} />
      <Button kind="main" onClick={() => void startApp()}>
        {t.common.retry}
      </Button>
    </div>
  );
}
