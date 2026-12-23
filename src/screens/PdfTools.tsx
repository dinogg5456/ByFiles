import { ArrowDown10, ArrowLeftRight, Combine, Crop, FilePlus, FileStack, ImagePlus, Images, KeyRound, LockKeyhole, RotateCw, Scissors, Shrink, SquarePen, Stamp, Signature, Tags, type LucideIcon } from "lucide-react";
import { useState, type ComponentType } from "react";
import { Button } from "../components/controls";
import { DropZone } from "../components/DropZone";
import { FileName } from "../components/FileName";
import { FormatBadge } from "../components/FormatBadge";
import { JobLine } from "../components/JobParts";
import { moveItem } from "../components/Sortable";
import { useT } from "../i18n";
import type { FileInfo, FormatInfo, PdfTool } from "../lib/api";
import { backend, platform } from "../lib/backend";
import { pdfRequest } from "../lib/pdfRequest";
import { useCatalog } from "../state/app";
import { currentOutputDir } from "../state/convert";
import { useIntake } from "../state/intake";
import { addJobs } from "../state/jobs";
import { passwordFor } from "../state/previews";
import { notify, notifyError } from "../state/ui";
import { CropTool, RedactTool, SignTool } from "./pdf/AreaTools";
import { DocumentGate } from "./pdf/DocumentGate";
import { CompressTool, ExtractTool, FromImagesTool, MergeTool, NumberTool, ProtectTool, UnlockTool, WatermarkTool, type FileToolProps } from "./pdf/FileTools";
import { MetadataTool } from "./pdf/MetadataTool";
import { ReorderTool, RotateTool, SplitTool } from "./pdf/PageTools";

type ToolId = Exclude<PdfTool["kind"], "ocr">;
/** They work on one PDF at a time. */
const PAGE_TOOLS = { split: SplitTool, reorder: ReorderTool, rotate: RotateTool, sign: SignTool, redact: RedactTool, crop: CropTool, metadata: MetadataTool };
const FILE_TOOLS: Record<Exclude<ToolId, keyof typeof PAGE_TOOLS | "merge" | "fromImages">, ComponentType<FileToolProps>> = {
  compress: CompressTool, protect: ProtectTool, unlock: UnlockTool, watermark: WatermarkTool, number: NumberTool, extractImages: ExtractTool,
};
const GROUPS: [group: "arrange" | "edit" | "protect", tools: [ToolId, LucideIcon][]][] = [
  ["arrange", [["merge", Combine], ["split", Scissors], ["reorder", ArrowLeftRight], ["rotate", RotateCw], ["compress", Shrink], ["fromImages", ImagePlus], ["extractImages", Images]]],
  ["edit", [["sign", Signature], ["watermark", Stamp], ["number", ArrowDown10], ["crop", Crop], ["metadata", Tags]]],
  ["protect", [["protect", LockKeyhole], ["unlock", KeyRound], ["redact", SquarePen]]],
];
/** The PDF engine reads pixels; SVG has its own route in Convertir. */
const isPicture = (format?: FormatInfo) => format?.family === "image" && format.id !== "svg";
const isPageTool = (tool: ToolId): tool is keyof typeof PAGE_TOOLS => tool in PAGE_TOOLS;

export default function PdfToolsScreen() {
  const t = useT();
  const [tool, setTool] = useState<ToolId>("merge");
  const { formats } = useCatalog();
  const [pdfs, setPdfs] = useState<FileInfo[]>([]);
  const [images, setImages] = useState<FileInfo[]>([]);
  const wantsImages = tool === "fromImages";
  const [files, setFiles] = wantsImages ? [images, setImages] : [pdfs, setPdfs];
  const [activePath, setActivePath] = useState<string | null>(null);
  const [results, setResults] = useState<Partial<Record<ToolId, number[]>>>({});
  const single = isPageTool(tool);
  const active = files.find((file) => file.path === activePath) ?? files[0];

  async function add(paths: string[]) {
    if (paths.length === 0) return;
    try {
      const found = await backend.inspect(paths);
      const good = found.filter((file) => (wantsImages ? isPicture(formats.get(file.format ?? "")) : file.format === "pdf"));
      const left = found.length - good.length;
      if (left) notify(wantsImages ? t.pdf.notImage(left) : t.pdf.notPdf(left));
      setFiles((current) => [...current, ...good.filter((file) => !current.some((other) => other.path === file.path))]);
      if (good.length && !wantsImages) setActivePath(good[0].path);
    } catch (error) {
      notifyError(error);
    }
  }
  async function pick() {
    const extensions = [...formats.values()].filter(isPicture).flatMap((format) => format.extensions);
    try {
      await add(await platform.pickFiles(wantsImages ? { title: t.pdf.chooseImages, multiple: true, filter: { name: t.families.image, extensions } } : { title: t.pdf.choosePdf, multiple: !single, filter: { name: "PDF", extensions: ["pdf"] } }));
    } catch (error) {
      notifyError(error);
    }
  }
  useIntake({ add: (paths) => void add(paths), pick: () => void pick() });

  async function run(request: PdfTool, targets: FileInfo[][]) {
    try {
      const outputDir = currentOutputDir();
      const jobs = await Promise.all(targets.map((inputs) => backend.runPdfTool(pdfRequest(inputs.map((file) => file.path), request, passwordFor), outputDir)));
      addJobs(jobs);
      setResults((all) => ({ ...all, [tool]: [...jobs.map((job) => job.id), ...(all[tool] ?? [])].slice(0, 50) }));
    } catch (error) {
      notifyError(error);
    }
  }
  const remove = (path: string) => setFiles((current) => current.filter((file) => file.path !== path));

  function workspace() {
    if (files.length === 0 && wantsImages) return <DropZone title={t.pdf.dropImages} action={t.pdf.chooseImages} icon={ImagePlus} formats={["jpg", "png", "heic"]} onPick={() => void pick()} />;
    if (files.length === 0) return <DropZone title={single ? t.pdf.dropTitleOne : t.pdf.dropTitle} action={t.pdf.choosePdf} icon={FilePlus} formats={single ? ["pdf"] : ["pdf", "pdf", "pdf"]} onPick={() => void pick()} />;
    if (isPageTool(tool)) {
      const PageTool = PAGE_TOOLS[tool];
      return (
        <DocumentGate key={active.path} file={active}>
          {(document) => <PageTool key={tool} document={document} onRun={(request) => void run(request, [[active]])} />}
        </DocumentGate>
      );
    }
    if (tool === "merge" || tool === "fromImages") {
      const OrderedTool = tool === "merge" ? MergeTool : FromImagesTool;
      return (
        <OrderedTool
          files={files}
          onRemove={remove}
          onMove={(from, to) => setFiles((current) => moveItem(current, from, to))}
          onSort={() => setFiles((current) => current.toSorted((a, b) => a.name.localeCompare(b.name, t.locale, { numeric: true })))}
          onRun={(request) => void run(request, [files])}
        />
      );
    }
    const FileTool = FILE_TOOLS[tool];
    return <FileTool key={tool} files={files} onRemove={remove} onRun={(request) => void run(request, files.map((file) => [file]))} />;
  }

  const jobs = results[tool];
  return (
    <div className="tools">
      <nav className="tool-rail" aria-label={t.pdf.tools}>
        {GROUPS.map(([group, tools]) => (
          <section key={group} aria-label={t.pdf.groups[group]}>
            <h2>{t.pdf.groups[group]}</h2>
            {tools.map(([id, Icon]) => (
              <button key={id} type="button" aria-current={id === tool ? "page" : undefined} onClick={() => setTool(id)}>
                <Icon size={17} strokeWidth={1.8} aria-hidden />
                {t.pdf.names[id]}
              </button>
            ))}
          </section>
        ))}
      </nav>
      <section className="tool-work">
        <header className="tool-head">
          <div className="tool-title">
            <h1>{t.pdf.names[tool]}</h1>
            {single && active ? (
              <div className="tool-document">
                {files.length > 1 ? (
                  <select className="input" aria-label={t.pdf.choosePdf} value={active.path} onChange={(event) => setActivePath(event.target.value)}>
                    {files.map((file) => (
                      <option key={file.path} value={file.path}>
                        {file.name}
                      </option>
                    ))}
                  </select>
                ) : (
                  <>
                    <FormatBadge format="pdf" size="s" />
                    <FileName name={active.name} />
                  </>
                )}
              </div>
            ) : null}
            {files.length === 0 ? null : (
              <Button icon={single ? FileStack : FilePlus} onClick={() => void pick()}>
                {wantsImages ? t.pdf.addImages : single ? t.pdf.changePdf : t.pdf.addPdf}
              </Button>
            )}
          </div>
          <p>{t.pdf.intro[tool]}</p>
        </header>
        {jobs?.length ? (
          <div className="results">
            <h2>{t.pdf.results}</h2>
            <ul className="rows">
              {jobs.map((id) => (
                <JobLine key={id} id={id} />
              ))}
            </ul>
          </div>
        ) : null}
        {workspace()}
      </section>
    </div>
  );
}
