import { ChevronLeft, ChevronRight, Lock } from "lucide-react";
import { useState } from "react";
import { useT } from "../i18n";
import type { FileInfo } from "../lib/api";
import { formatBytes } from "../lib/display";
import { fileName } from "../lib/paths";
import { useCatalog } from "../state/app";
import { useJob } from "../state/jobs";
import { rememberPassword, usePreview } from "../state/previews";
import { Button, IconButton, Segmented } from "./controls";
import { PasswordDialog } from "./Dialog";
import { ErrorText } from "./ErrorText";
import { FileName } from "./FileName";
import { FormatBadge } from "./FormatBadge";

function usePreviewable() {
  const { formats } = useCatalog();
  return (format: string | null) => format === "pdf" || (format !== null && formats.get(format)?.family === "image");
}

/** Give it key={file.path} so page and view start over with each file. */
export function PreviewPane({ file, jobId }: { file: FileInfo; jobId: number | null }) {
  const t = useT();
  const previewable = usePreviewable();
  const job = useJob(jobId);
  const output = job?.state === "done" && previewable(job.to) ? job.outputs[0] : undefined;
  const [view, setView] = useState<"original" | "result">("original");
  const showResult = view === "result" && output !== undefined;
  const path = showResult ? output : previewable(file.format) ? file.path : null;
  return (
    <div className="preview">
      {output ? (
        <Segmented
          label={t.convert.preview}
          value={showResult ? "result" : "original"}
          choices={[
            { value: "original", label: t.preview.original },
            { value: "result", label: t.preview.result },
          ]}
          onChange={setView}
        />
      ) : null}
      {path === null ? (
        <div className="preview-none">
          <FormatBadge format={file.format!} size="l" />
          <p>{t.preview.unavailable}</p>
        </div>
      ) : (
        <PageView key={path} path={path} />
      )}
      <div className="preview-caption">
        <FileName name={showResult ? fileName(output) : file.name} />
        {showResult ? null : <span>{formatBytes(file.size, t)}</span>}
      </div>
    </div>
  );
}

function PageView({ path }: { path: string }) {
  const t = useT();
  const [page, setPage] = useState(1);
  const [asking, setAsking] = useState(false);
  const result = usePreview(path, page, 900);
  const [pages, setPages] = useState(1);
  if (result.state === "ready" && result.preview.pages !== pages) setPages(result.preview.pages);
  return (
    <>
      <div
        className="preview-stage"
        aria-busy={result.state === "loading"}
        onKeyDown={(event) => {
          if (event.key === "ArrowLeft") setPage(Math.max(1, page - 1));
          if (event.key === "ArrowRight") setPage(Math.min(pages, page + 1));
        }}
        tabIndex={pages > 1 ? 0 : -1}
      >
        {result.state === "ready" ? (
          <img src={result.preview.dataUrl} width={result.preview.width} height={result.preview.height} alt={t.preview.alt(fileName(path), page)} draggable={false} />
        ) : result.state === "loading" ? (
          <span className="page-skeleton" />
        ) : result.error.code === "password" ? (
          <div className="preview-locked">
            <Lock size={26} aria-hidden />
            <p>{t.preview.locked}</p>
            <Button kind="main" onClick={() => setAsking(true)}>
              {t.jobs.enterPassword}
            </Button>
          </div>
        ) : (
          <ErrorText error={result.error} />
        )}
      </div>
      {pages > 1 ? (
        <div className="pager">
          <IconButton icon={ChevronLeft} label={t.common.previousPage} disabled={page <= 1} onClick={() => setPage(page - 1)} />
          <span>{t.common.pageOf(page, pages)}</span>
          <IconButton icon={ChevronRight} label={t.common.nextPage} disabled={page >= pages} onClick={() => setPage(page + 1)} />
        </div>
      ) : null}
      {asking ? (
        <PasswordDialog
          name={fileName(path)}
          onClose={() => setAsking(false)}
          onSubmit={(password) => {
            rememberPassword(path, password);
            setAsking(false);
          }}
        />
      ) : null}
    </>
  );
}
