import { FilePlus, X } from "lucide-react";
import { useId, useState } from "react";
import { Button, IconButton } from "../components/controls";
import { DropZone } from "../components/DropZone";
import { FileName } from "../components/FileName";
import { FormatBadge } from "../components/FormatBadge";
import { JobLine } from "../components/JobParts";
import { OcrLanguageSelect } from "../components/OptionsPanel";
import { useT } from "../i18n";
import type { FileInfo, Job } from "../lib/api";
import { backend, platform } from "../lib/backend";
import { formatBytes } from "../lib/display";
import { useCatalog } from "../state/app";
import { currentOutputDir } from "../state/convert";
import { useIntake } from "../state/intake";
import { addJobs } from "../state/jobs";
import { passwordFor } from "../state/previews";
import { ocrLanguages } from "../state/resources";
import { notify, notifyError } from "../state/ui";
import { OutputMenu } from "./OutputMenu";

type Output = "pdf" | "docx" | "txt";
const OUTPUTS: Output[] = ["pdf", "docx", "txt"];

export default function OcrScreen() {
  const t = useT();
  const catalog = useCatalog();
  const radioName = useId();
  const [files, setFiles] = useState<FileInfo[]>([]);
  const [output, setOutput] = useState<Output>("pdf");
  const [language, setLanguage] = useState<string | null>(null);
  const [results, setResults] = useState<number[]>([]);
  const languages = ocrLanguages.use();

  const readable = (file: FileInfo) => file.format === "pdf" || (file.format !== null && file.format !== "svg" && catalog.formats.get(file.format)?.family === "image");
  const possible = (file: FileInfo) => (file.format === "pdf" && output === "pdf") || catalog.route(file.format!, output) !== undefined;
  const ready = files.filter(possible);

  async function add(paths: string[]) {
    if (paths.length === 0) return;
    try {
      const found = await backend.inspect(paths);
      const good = found.filter(readable);
      if (good.length < found.length) notify(t.ocr.notReadable(found.length - good.length));
      setFiles((current) => [...current, ...good.filter((file) => !current.some((other) => other.path === file.path))]);
    } catch (error) {
      notifyError(error);
    }
  }
  async function pick() {
    const extensions = [...catalog.formats.values()].filter((format) => format.id === "pdf" || (format.family === "image" && format.id !== "svg")).flatMap((format) => format.extensions);
    try {
      await add(await platform.pickFiles({ title: t.common.chooseFiles, multiple: true, filter: { name: t.common.supportedFiles, extensions } }));
    } catch (error) {
      notifyError(error);
    }
  }
  useIntake({ add: (paths) => void add(paths), pick: () => void pick() });

  async function run() {
    const outputDir = currentOutputDir();
    const send = async (file: FileInfo): Promise<Job[]> => {
      const password = passwordFor(file.path) ?? null;
      if (file.format === "pdf" && output === "pdf") return [await backend.runPdfTool({ inputs: [file.path], tool: { kind: "ocr", language }, password }, outputDir)];
      return backend.enqueue([{ path: file.path, from: file.format!, to: output }], { ocr: "always", ocrLanguage: language, password }, outputDir);
    };
    const settled = await Promise.allSettled(ready.map(send));
    const jobs = settled.flatMap((result) => (result.status === "fulfilled" ? result.value : []));
    addJobs(jobs);
    setResults((current) => [...jobs.map((job) => job.id), ...current].slice(0, 100));
    const sent = new Set(ready.filter((_, i) => settled[i].status === "fulfilled").map((file) => file.path));
    setFiles((current) => current.filter((file) => !sent.has(file.path)));
    const failure = settled.find((result) => result.status === "rejected");
    if (failure) notifyError(failure.reason);
  }

  return (
    <div className="ocr">
      <div className="ocr-main">
        <header className="page-head">
          <div>
            <h1>{t.ocr.title}</h1>
            <p>{t.ocr.body}</p>
          </div>
          {files.length ? (
            <Button icon={FilePlus} onClick={() => void pick()}>
              {t.convert.addFiles}
            </Button>
          ) : null}
        </header>
        {files.length ? (
          <ul className="rows">
            {files.map((file) => (
              <li key={file.path} className="row" data-state={possible(file) ? undefined : "failed"}>
                <div className="row-main">
                  <FormatBadge format={file.format!} />
                  <span className="row-text">
                    <FileName name={file.name} />
                    <small>{possible(file) ? formatBytes(file.size, t) : t.ocr.noRoute}</small>
                  </span>
                  <IconButton icon={X} label={`${t.common.remove}: ${file.name}`} onClick={() => setFiles((current) => current.filter((other) => other !== file))} />
                </div>
              </li>
            ))}
          </ul>
        ) : (
          <DropZone title={t.ocr.dropTitle} action={t.common.chooseFiles} icon={FilePlus} formats={["jpg", "pdf", "png"]} onPick={() => void pick()} />
        )}
        {results.length ? (
          <section className="results">
            <h2>{t.pdf.results}</h2>
            <ul className="rows">
              {results.map((id) => (
                <JobLine key={id} id={id} />
              ))}
            </ul>
          </section>
        ) : null}
      </div>
      <aside className="ocr-side">
        <ScanDrawing />
        <fieldset className="output-cards">
          <legend>{t.ocr.output}</legend>
          {OUTPUTS.map((id) => (
            <label key={id}>
              <input type="radio" name={radioName} checked={id === output} onChange={() => setOutput(id)} />
              <FormatBadge format={id} />
              <span>
                {t.ocr.outputs[id][0]}
                <small>{t.ocr.outputs[id][1]}</small>
              </span>
            </label>
          ))}
        </fieldset>
        <OcrLanguageSelect value={language} onChange={setLanguage} />
        {languages?.length ? <p className="field-hint">{t.ocr.languageHint}</p> : null}
      </aside>
      <footer className="action-bar">
        <OutputMenu />
        <span className="spacer" />
        <Button kind="main" className="btn-big" disabled={ready.length === 0 || languages?.length === 0} onClick={() => void run()}>
          {ready.length ? t.ocr.start(ready.length) : t.ocr.startNone}
        </Button>
      </footer>
    </div>
  );
}

const WORDS = [[14, 42], [62, 30], [98, 48]];
/** Left of the light it is a photo of a page; behind it the words are already text. */
function ScanDrawing() {
  const lines = (className: string) => (
    <g className={className}>
      {Array.from({ length: 7 }, (_, row) =>
        WORDS.map(([x, width], i) => (row === 6 && i === 2 ? null : <rect key={`${row}${i}`} x={x + (row % 3) * (i ? 3 : 0)} y={22 + row * 15} width={width - (row % 2) * 6} height="8" rx="1.500" />)),
      )}
    </g>
  );
  return (
    <svg className="scan" viewBox="0 0 160 136" aria-hidden>
      <path className="scan-page" d="M0 6a6 6 0 0 1 6-6h132l22 22v114H0Z" />
      <path className="scan-fold" d="M138 0v16a6 6 0 0 0 6 6h16Z" />
      {lines("scan-raw")}
      {lines("scan-read")}
      <rect className="scan-light" x="-1" y="12" width="3" height="124" />
    </svg>
  );
}
