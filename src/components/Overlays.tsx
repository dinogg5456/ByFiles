import { X } from "lucide-react";
import { useT } from "../i18n";
import { useStore } from "../lib/store";
import { draggingStore } from "../state/intake";
import { announcementStore, dismissNotice, noticesStore, screenStore } from "../state/ui";
import { IconButton } from "./controls";
import { ErrorText } from "./ErrorText";

export function Notices() {
  const t = useT();
  const notices = useStore(noticesStore);
  return (
    <div className="notices" role="alert">
      {notices.map((notice) => (
        <div key={notice.id} className={`notice notice-${notice.kind}`}>
          {notice.kind === "error" ? <ErrorText error={notice.error} /> : <p>{notice.text}</p>}
          <IconButton icon={X} size={16} label={t.common.close} onClick={() => dismissNotice(notice.id)} />
        </div>
      ))}
    </div>
  );
}

export function LiveRegion() {
  return (
    <div className="sr-only" aria-live="polite">
      {useStore(announcementStore)}
    </div>
  );
}

export function DropOverlay() {
  const t = useT();
  const count = useStore(draggingStore);
  const screen = useStore(screenStore);
  if (count === 0) return null;
  return (
    <div className="drop-overlay" aria-hidden>
      <p>
        <strong>{t.drop.release(count)}</strong>
        {screen === "pdf" ? t.drop.pdf : screen === "ocr" ? t.drop.ocr : screen === "office" ? t.nav.office : t.drop.convert}
      </p>
    </div>
  );
}
