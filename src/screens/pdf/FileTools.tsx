// Tools that take whole PDFs: joining them, or doing the same thing to each one.
import { ArrowDownAZ, GripVertical, KeyRound, X } from "lucide-react";
import { memo, useState, type CSSProperties, type ReactNode } from "react";
import { Button, Field, IconButton, PasswordField, RadioList, Segmented, Stepper } from "../../components/controls";
import { PasswordDialog } from "../../components/Dialog";
import { FileName } from "../../components/FileName";
import { FormatBadge } from "../../components/FormatBadge";
import { PageThumb, THUMB_WIDTH } from "../../components/PageThumb";
import { SortableArea, useSortableItem } from "../../components/Sortable";
import { useT } from "../../i18n";
import type { FileInfo, PdfTool } from "../../lib/api";
import { formatBytes } from "../../lib/display";
import { useCatalog } from "../../state/app";
import { rememberPassword, useLocked, usePreview } from "../../state/previews";
import { RunBar } from "./RunBar";

interface FileListProps { files: readonly FileInfo[]; onRemove: (path: string) => void }
export interface FileToolProps extends FileListProps { onRun: (tool: PdfTool) => void }

interface OrderedToolProps extends FileToolProps { onMove: (from: number, to: number) => void; onSort: () => void }

export function MergeTool({ files, onRun, ...list }: OrderedToolProps) {
  const t = useT();
  const locked = useLocked(files.map((file) => file.path));
  return (
    <>
      <OrderedFiles files={files} label={t.pdf.fileOrder} {...list} />
      <RunBar label={t.pdf.action.merge(files.length)} problem={files.length < 2 ? t.pdf.needTwo : locked ? t.pdf.needPasswords : null} onRun={() => onRun({ kind: "merge" })} />
    </>
  );
}

type PageSize = Extract<PdfTool, { kind: "fromImages" }>["pageSize"];
const PAGE_SIZES: PageSize[] = ["fit", "a4", "letter"];

export function FromImagesTool({ files, onRun, ...list }: OrderedToolProps) {
  const t = useT();
  const [pageSize, setPageSize] = useState<PageSize>("fit");
  const [margin, setMargin] = useState(0);
  return (
    <>
      <div className="tool-split">
        <div className="tool-side">
          <RadioList label={t.pdf.pageSize} value={pageSize} choices={PAGE_SIZES.map((value) => ({ value, label: t.pdf.pageSizes[value][0], hint: t.pdf.pageSizes[value][1] }))} onChange={setPageSize} />
          <Field label={t.pdf.margin}>{(ids) => <Stepper id={ids.id} label={t.pdf.margin} value={margin} min={0} max={50} onChange={setMargin} />}</Field>
        </div>
        <div className="tool-column">
          <OrderedFiles files={files} label={t.pdf.imageOrder} {...list} />
        </div>
      </div>
      <RunBar label={t.pdf.action.fromImages(files.length)} problem={null} onRun={() => onRun({ kind: "fromImages", pageSize, margin })} />
    </>
  );
}

function OrderedFiles({ files, label, onRemove, onMove, onSort }: Omit<OrderedToolProps, "onRun"> & { label: string }) {
  const t = useT();
  return (
    <>
      <div className="tool-bar">
        <span className="muted">{t.common.files(files.length)}</span>
        <span className="spacer" />
        <Button kind="quiet" icon={ArrowDownAZ} disabled={files.length < 2} onClick={onSort}>
          {t.pdf.sortByName}
        </Button>
      </div>
      <div className="tool-scroll">
        <SortableArea ids={files.map((file) => file.path)} layout="list" onMove={onMove}>
          <ol className="merge-list" aria-label={label}>
            {files.map((file, i) => (
              <MergeRow key={file.path} file={file} position={i + 1} onRemove={onRemove} />
            ))}
          </ol>
        </SortableArea>
      </div>
    </>
  );
}

const MergeRow = memo(function MergeRow({ file, position, onRemove }: { file: FileInfo; position: number; onRemove: (path: string) => void }) {
  const t = useT();
  const { itemRef, itemStyle, handle, isDragging } = useSortableItem(file.path);
  const first = usePreview(file.path, 1, THUMB_WIDTH);
  const isPdf = file.format === "pdf";
  const label = useCatalog().formats.get(file.format!)?.label;
  const locked = first.state === "failed" && first.error.code === "password";
  const [asking, setAsking] = useState(false);
  return (
    <li ref={itemRef} style={itemStyle} className="merge-row" data-lifted={isDragging || undefined}>
      <button type="button" className="grip" {...handle} aria-label={t.sort.handle(file.name)}>
        <GripVertical size={18} aria-hidden />
      </button>
      <span className="merge-position">{position}</span>
      <span className="merge-thumb">
        <PageThumb path={file.path} page={1} ratio={isPdf ? 0.707 : 1} />
      </span>
      <span className="row-text">
        <FileName name={file.name} />
        <small>
          {!isPdf ? <span>{label}</span> : first.state === "ready" ? <span>{t.pdf.pageCount(first.preview.pages)}</span> : null}
          <span>{formatBytes(file.size, t)}</span>
          {locked ? <span className="row-locked">{t.pdf.locked}</span> : null}
        </small>
      </span>
      {locked ? (
        <Button icon={KeyRound} onClick={() => setAsking(true)}>
          {t.jobs.enterPassword}
        </Button>
      ) : null}
      {asking ? (
        <PasswordDialog
          name={file.name}
          onClose={() => setAsking(false)}
          onSubmit={(password) => {
            rememberPassword(file.path, password);
            setAsking(false);
          }}
        />
      ) : null}
      <IconButton icon={X} label={`${t.common.remove}: ${file.name}`} onClick={() => onRemove(file.path)} />
    </li>
  );
});

/** File list on the left, settings of the tool on the right. */
function EachFile({ files, onRemove, children, stage }: FileListProps & { children?: ReactNode; stage?: ReactNode }) {
  const t = useT();
  return (
    <div className="tool-split">
      {children ? <div className="tool-side">{children}</div> : null}
      <div className="tool-scroll">
        {stage}
        <ul className="rows">
          {files.map((file) => (
            <li key={file.path} className="row">
              <div className="row-main">
                <FormatBadge format="pdf" />
                <span className="row-text">
                  <FileName name={file.name} />
                  <small>{formatBytes(file.size, t)}</small>
                </span>
                <IconButton icon={X} label={`${t.common.remove}: ${file.name}`} onClick={() => onRemove(file.path)} />
              </div>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

export function CompressTool({ files, onRemove, onRun }: FileToolProps) {
  const t = useT();
  const [quality, setQuality] = useState(65);
  return (
    <>
      <EachFile files={files} onRemove={onRemove}>
        <RadioList label={t.options.quality} value={quality} choices={[40, 65, 85].map((value) => ({ value, label: t.pdf.compressLevels[value][0], hint: t.pdf.compressLevels[value][1] }))} onChange={setQuality} />
      </EachFile>
      <RunBar label={t.pdf.action.compress} problem={null} onRun={() => onRun({ kind: "compress", quality })} />
    </>
  );
}

export function ProtectTool({ files, onRemove, onRun }: FileToolProps) {
  const t = useT();
  const [password, setPassword] = useState("");
  const [repeat, setRepeat] = useState("");
  const mismatch = repeat !== "" && repeat !== password;
  return (
    <>
      <EachFile files={files} onRemove={onRemove}>
        <PasswordField label={t.pdf.newPassword} value={password} onChange={setPassword} hint={t.pdf.passwordWarning} />
        <PasswordField label={t.pdf.repeatPassword} value={repeat} onChange={setRepeat} error={mismatch ? t.pdf.passwordMismatch : null} />
      </EachFile>
      <RunBar label={t.pdf.action.protect} problem={!password ? t.pdf.needPassword : password !== repeat ? t.pdf.needRepeat : null} onRun={() => onRun({ kind: "protect", password })} />
    </>
  );
}

export function UnlockTool({ files, onRemove, onRun }: FileToolProps) {
  const t = useT();
  const [password, setPassword] = useState("");
  return (
    <>
      <EachFile files={files} onRemove={onRemove}>
        <PasswordField label={t.pdf.currentPassword} value={password} onChange={setPassword} />
      </EachFile>
      <RunBar label={t.pdf.action.unlock} problem={password ? null : t.pdf.needPassword} onRun={() => onRun({ kind: "unlock", password })} />
    </>
  );
}

type Position = Extract<PdfTool, { kind: "watermark" }>["position"];
const POSITIONS: Position[] = ["diagonal", "center", "top", "bottom"];

export function WatermarkTool({ files, onRemove, onRun }: FileToolProps) {
  const t = useT();
  const [text, setText] = useState(t.pdf.watermarkDefault);
  const [opacity, setOpacity] = useState(25);
  const [position, setPosition] = useState<Position>("diagonal");
  return (
    <>
      <EachFile
        files={files}
        onRemove={onRemove}
        stage={
          <Stamped file={files[0]}>
            <span className={`mark mark-${position}`} style={{ opacity: opacity / 100, "--len": Math.max(6, text.length) } as CSSProperties}>
              {text}
            </span>
          </Stamped>
        }
      >
        <Field label={t.pdf.watermarkText}>{(ids) => <input {...ids} className="input" value={text} maxLength={80} onChange={(event) => setText(event.target.value)} />}</Field>
        <div className="field">
          <span className="field-label">{t.pdf.position}</span>
          <Segmented className="segmented-wrap" label={t.pdf.position} value={position} choices={POSITIONS.map((value) => ({ value, label: t.pdf.positions[value] }))} onChange={setPosition} />
        </div>
        <Field label={`${t.pdf.opacity}: ${opacity} %`}>
          {(ids) => <input {...ids} type="range" min={5} max={100} step={5} value={opacity} style={{ "--fill": `${((opacity - 5) / 95) * 100}%` } as CSSProperties} onChange={(event) => setOpacity(event.target.valueAsNumber)} />}
        </Field>
      </EachFile>
      <RunBar label={t.pdf.action.watermark} problem={text.trim() ? null : t.pdf.needText} onRun={() => onRun({ kind: "watermark", text: text.trim(), opacity: opacity / 100, position })} />
    </>
  );
}

export function NumberTool({ files, onRemove, onRun }: FileToolProps) {
  const t = useT();
  const formats = Object.keys(t.pdf.numberFormats);
  const [start, setStart] = useState(1);
  const [index, setIndex] = useState(0);
  const first = usePreview(files[0].path, 1, THUMB_WIDTH);
  const total = (first.state === "ready" ? first.preview.pages : 1) + start - 1;
  return (
    <>
      <EachFile
        files={files}
        onRemove={onRemove}
        stage={
          <Stamped file={files[0]}>
            <span className="page-stamp">{formats[index].replace("{n}", String(start)).replace("{total}", String(total))}</span>
          </Stamped>
        }
      >
        <RadioList label={t.pdf.numberFormat} value={index} choices={formats.map((format, value) => ({ value, label: t.pdf.numberFormats[format] }))} onChange={setIndex} />
        <Field label={t.pdf.numberStart}>{(ids) => <Stepper id={ids.id} label={t.pdf.numberStart} value={start} min={1} max={9999} onChange={setStart} />}</Field>
      </EachFile>
      <RunBar label={t.pdf.action.number} problem={null} onRun={() => onRun({ kind: "number", start, format: formats[index] })} />
    </>
  );
}

/** First page of the file with a live sample of what will be added. */
function Stamped({ file, children }: { file: FileInfo; children: ReactNode }) {
  const first = usePreview(file.path, 1, 700);
  if (first.state !== "ready") return null;
  const { dataUrl, width, height } = first.preview;
  return (
    <div className="stamped" style={{ aspectRatio: width / height }} aria-hidden>
      <img src={dataUrl} alt="" draggable={false} />
      {children}
    </div>
  );
}

export function ExtractTool({ files, onRemove, onRun }: FileToolProps) {
  const t = useT();
  return (
    <>
      <EachFile files={files} onRemove={onRemove} />
      <RunBar label={t.pdf.action.extractImages} problem={null} onRun={() => onRun({ kind: "extractImages" })} />
    </>
  );
}
