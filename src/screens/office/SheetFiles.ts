// Files of the Excel tools: what they accept, and what is known about each one.
import { useEffect, useState } from "react";
import { moveItem } from "../../components/Sortable";
import { getDict, useT } from "../../i18n";
import type { ApiError, FileInfo, SheetInfo } from "../../lib/api";
import { backend, platform, toApiError } from "../../lib/backend";
import { getCatalog } from "../../state/app";
import { useIntake } from "../../state/intake";
import { notify, notifyError } from "../../state/ui";
import { createScan } from "./SheetScan";

export type Accept = "sheets" | "office";
const FORMATS: Record<Accept, readonly string[]> = { sheets: ["xlsx", "xls", "ods", "csv"], office: ["docx", "xlsx", "pptx"] };

export async function inspectFor(accept: Accept, paths: string[]): Promise<FileInfo[]> {
  if (paths.length === 0) return [];
  try {
    // Office leaves a "~$" companion beside every open file.
    const found = (await backend.inspect(paths)).filter((file) => !file.name.startsWith("~$"));
    const good = found.filter((file) => FORMATS[accept].includes(file.format ?? ""));
    if (good.length < found.length) notify(getDict().sheetTools.rejected[accept](found.length - good.length));
    return good;
  } catch (error) {
    notifyError(error);
    return [];
  }
}

export async function pickFor(accept: Accept, multiple: boolean): Promise<string[]> {
  const t = getDict();
  const formats = getCatalog().formats;
  try {
    return await platform.pickFiles({
      title: multiple ? t.common.chooseFiles : t.sheetTools.chooseFile,
      multiple,
      filter: { name: t.sheetTools.accepts[accept], extensions: FORMATS[accept].flatMap((id) => formats.get(id)?.extensions ?? [id]) },
    });
  } catch (error) {
    notifyError(error);
    return [];
  }
}

export type Known<T> = { state: "loading" } | { state: "ready"; value: T } | { state: "failed"; error: ApiError };
export const LOADING: Known<never> = { state: "loading" };
interface Answer<I, T> { /** undefined while it is being asked again. */ input: I | undefined; known: Known<T> }

/** One question per file, `limit` at a time. `work` must not change between renders; `paths` and `input` only when they mean something else. */
export function useScan<I, T>(limit: number, work: (path: string, input: I) => Promise<T>, paths: readonly string[], input: I) {
  const [answers, setAnswers] = useState<Readonly<Record<string, Answer<I, T>>>>({});
  const [scan] = useState(() =>
    createScan<I, T>(limit, work, (path, asked, outcome) =>
      setAnswers((all) => ({ ...all, [path]: { input: asked, known: outcome.ok ? { state: "ready", value: outcome.value } : { state: "failed", error: toApiError(outcome.error) } } })),
    ),
  );
  useEffect(() => scan.sync(paths, input), [scan, paths, input]);
  function refresh(path: string) {
    // A failed file goes back to loading; a good one keeps its data until the new one arrives.
    setAnswers((all) => {
      if (!all[path]) return all;
      const { [path]: old, ...rest } = all;
      return old.known.state === "failed" ? rest : { ...rest, [path]: { input: undefined, known: old.known } };
    });
    scan.refresh(path);
  }
  return { answers, refresh };
}

const readSheets = (path: string) => backend.sheetInfo(path);
export function useSheets(paths: readonly string[]) {
  const { answers, refresh } = useScan<null, SheetInfo[]>(4, readSheets, paths, null);
  return { known: (path: string): Known<SheetInfo[]> => answers[path]?.known ?? LOADING, refresh };
}

/** The files of a tool that takes many. Adding one again reads it again. */
export function useFileList(accept: Accept, onRepeated: (path: string) => void) {
  const t = useT();
  const [files, setFiles] = useState<FileInfo[]>([]);
  async function add(paths: string[]) {
    const good = await inspectFor(accept, paths);
    setFiles((current) => [...current, ...good.filter((file, i) => !current.some((other) => other.path === file.path) && good.findIndex((other) => other.path === file.path) === i)]);
    for (const file of good) onRepeated(file.path);
  }
  const pick = async () => add(await pickFor(accept, true));
  useIntake({ add: (paths) => void add(paths), pick: () => void pick() });
  return {
    files,
    pick: () => void pick(),
    remove: (path: string) => setFiles((current) => current.filter((file) => file.path !== path)),
    clear: () => setFiles([]),
    move: (from: number, to: number) => setFiles((current) => moveItem(current, from, to)),
    sort: () => setFiles((current) => current.toSorted((a, b) => a.name.localeCompare(b.name, t.locale, { numeric: true }))),
  };
}
