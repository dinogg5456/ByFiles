import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { useStore } from "../lib/store";
import { draggingStore } from "../state/intake";
import { Button } from "./controls";
import { FormatBadge } from "./FormatBadge";

/** Empty state of the PDF tools and OCR. The whole window accepts the drop; this shows where files land. */
export function DropZone({ title, action, icon, formats, onPick, children }: { title: string; action: string; icon: LucideIcon; formats: string[]; onPick: () => void; children?: ReactNode }) {
  const dragging = useStore(draggingStore, (count) => count > 0);
  return (
    <div className="dropzone" data-dragging={dragging || undefined}>
      <span className="dropzone-sheets" aria-hidden>
        {formats.map((format, i) => (
          <FormatBadge key={i} format={format} size="l" />
        ))}
      </span>
      <h3>{title}</h3>
      <Button kind="main" icon={icon} onClick={onPick}>
        {action}
      </Button>
      {children}
    </div>
  );
}
