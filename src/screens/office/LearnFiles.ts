import { useState } from "react";
import { useT } from "../../i18n";
import type { FileInfo, FormatInfo } from "../../lib/api";
import { backend, platform } from "../../lib/backend";
import { useCatalog } from "../../state/app";
import { useIntake } from "../../state/intake";
import { notify, notifyError } from "../../state/ui";

interface DocumentsOptions { accepts: (format: FormatInfo) => boolean; title: string; refused: (count: number) => string }

/** The files of a tool: dropped, chosen or removed. */
export function useDocuments({ accepts, title, refused }: DocumentsOptions) {
  const t = useT();
  const { formats } = useCatalog();
  const [files, setFiles] = useState<FileInfo[]>([]);
  async function add(paths: string[]) {
    if (paths.length === 0) return;
    try {
      const found = await backend.inspect(paths);
      const good = found.filter(({ format }) => format !== null && formats.has(format) && accepts(formats.get(format)!));
      if (good.length < found.length) notify(refused(found.length - good.length));
      if (good.length === 0) return;
      setFiles((current) => {
        const known = new Set(current.map((file) => file.path));
        return [...current, ...good.filter((file) => !known.has(file.path) && known.add(file.path))];
      });
    } catch (error) {
      notifyError(error);
    }
  }
  async function pick() {
    try {
      const extensions = [...formats.values()].filter(accepts).flatMap((format) => format.extensions);
      await add(await platform.pickFiles({ title, multiple: true, filter: { name: t.common.supportedFiles, extensions } }));
    } catch (error) {
      notifyError(error);
    }
  }
  useIntake({ add: (paths) => void add(paths), pick: () => void pick() });
  return { files, setFiles, pick: () => void pick() };
}
