import { Copy, Minus, Square, X } from "lucide-react";
import { useEffect, useState } from "react";
import { useT } from "../i18n";
import { platform } from "../lib/backend";
import { useStore } from "../lib/store";
import { notifyError, screenStore, type ScreenId } from "../state/ui";
import { Mark } from "./Brand";
import { ConfirmDialog } from "./Dialog";

export const SCREENS: ScreenId[] = ["convert", "office", "pdf", "ocr", "download", "auto", "history", "settings"];

export function TitleBar() {
  const t = useT();
  const screen = useStore(screenStore);
  return (
    <header className="titlebar" data-tauri-drag-region>
      <span className="brand" data-tauri-drag-region>
        <Mark size={21} />
        ByFiles
      </span>
      <nav aria-label={t.window.main} data-tauri-drag-region>
        {SCREENS.map((id, i) => (
          <button key={id} type="button" aria-current={id === screen ? "page" : undefined} title={`Ctrl+${i + 1}`} onClick={() => screenStore.set(id)}>
            {t.nav[id]}
          </button>
        ))}
      </nav>
      <WindowButtons />
    </header>
  );
}

function WindowButtons() {
  const t = useT();
  const [maximized, setMaximized] = useState(false);
  const [activeOnClose, setActiveOnClose] = useState(0);
  useEffect(() => {
    let live = true;
    const stops: (() => void)[] = [];
    const keep = (unlisten: () => void) => void (live ? stops.push(unlisten) : unlisten());
    const check = () => void platform.isMaximized().then((value) => live && setMaximized(value), notifyError);
    check();
    platform.onResized(check).then(keep, notifyError);
    platform.onCloseBlocked(setActiveOnClose).then(keep, notifyError);
    return () => {
      live = false;
      stops.forEach((stop) => stop());
    };
  }, []);
  const run = (action: () => Promise<void>) => void action().catch(notifyError);
  return (
    <div className="window-buttons">
      <button type="button" aria-label={t.window.minimize} onClick={() => run(platform.minimize)}>
        <Minus size={16} strokeWidth={1.6} aria-hidden />
      </button>
      <button type="button" aria-label={maximized ? t.window.restore : t.window.maximize} onClick={() => run(platform.toggleMaximize)}>
        {maximized ? <Copy size={14} strokeWidth={1.6} className="flip" aria-hidden /> : <Square size={13} strokeWidth={1.6} aria-hidden />}
      </button>
      <button type="button" className="window-close" aria-label={t.window.close} onClick={() => run(platform.close)}>
        <X size={17} strokeWidth={1.6} aria-hidden />
      </button>
      {activeOnClose ? (
        <ConfirmDialog
          title={t.quit.title}
          body={t.quit.body(activeOnClose)}
          cancel={t.quit.stay}
          confirm={t.quit.leave}
          onClose={() => setActiveOnClose(0)}
          onConfirm={() => run(platform.quit)}
        />
      ) : null}
    </div>
  );
}
