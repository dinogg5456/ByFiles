import { ArrowRight, FilePlus, FolderPlus } from "lucide-react";
import { Button } from "../components/controls";
import { FormatBadge } from "../components/FormatBadge";
import { OpenMark } from "../components/OpenMark";
import { useT } from "../i18n";
import { platform } from "../lib/backend";
import { formatLabel } from "../lib/display";
import { useStore } from "../lib/store";
import { useCatalog } from "../state/app";
import { addPaths, inspectingStore } from "../state/convert";
import { draggingStore } from "../state/intake";
import { notifyError } from "../state/ui";
import { pickFolder } from "./Convert";

const POPULAR: [string, string][] = [["pdf", "docx"], ["docx", "pdf"], ["jpg", "pdf"], ["heic", "jpg"], ["mp4", "mp3"], ["pdf", "xlsx"]];

export function ConvertEmpty({ onPick }: { onPick: () => void }) {
  const t = useT();
  const catalog = useCatalog();
  const dragging = useStore(draggingStore, (count) => count > 0);
  const checking = useStore(inspectingStore);
  const name = (id: string) => formatLabel(id, catalog, t);

  async function pickPair(from: string, to: string) {
    const extensions = catalog.formats.get(from)!.extensions;
    try {
      const paths = await platform.pickFiles({ title: t.convert.pair(name(from), name(to)), multiple: true, filter: { name: name(from), extensions } });
      await addPaths(paths, { from, to });
    } catch (error) {
      notifyError(error);
    }
  }

  return (
    <div className="empty" data-dragging={dragging || undefined}>
      <div className="empty-copy">
        <h1>{t.convert.emptyTitle}</h1>
        <p>{t.convert.emptyBody}</p>
        <div className="empty-actions">
          <Button kind="main" className="btn-big" icon={FilePlus} title="Ctrl+O" onClick={onPick} disabled={checking}>
            {checking ? t.convert.inspecting : t.common.chooseFiles}
          </Button>
          <Button className="btn-big" icon={FolderPlus} onClick={() => void pickFolder(t.common.chooseFolder)}>
            {t.common.chooseFolder}
          </Button>
        </div>
        <h2>{t.convert.popular}</h2>
        <ul className="popular">
          {POPULAR.filter(([from, to]) => catalog.route(from, to)).map(([from, to]) => (
            <li key={from + to}>
              <button type="button" onClick={() => void pickPair(from, to)}>
                <FormatBadge format={from} size="s" />
                <ArrowRight size={13} aria-hidden />
                <FormatBadge format={to} size="s" />
                <span>{t.convert.pair(name(from), name(to))}</span>
              </button>
            </li>
          ))}
        </ul>
      </div>
      <OpenMark />
    </div>
  );
}
