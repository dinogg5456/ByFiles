import { Trash2, X } from "lucide-react";
import { memo } from "react";
import { IconButton } from "../components/controls";
import { ErrorText } from "../components/ErrorText";
import { FileName } from "../components/FileName";
import { FormatBadge } from "../components/FormatBadge";
import { JobActions, JobError, JobProgress, JobStatus } from "../components/JobParts";
import { useT } from "../i18n";
import { formatBytes } from "../lib/display";
import { fileName, parentFolder } from "../lib/paths";
import { removeEntry } from "../state/convert";
import type { Entry } from "../state/files";
import { isActive, useJob } from "../state/jobs";

interface QueueRowProps { entry: Entry; to: string; shown: boolean; onShow: (id: string) => void }

/** Renders again only when its own entry or its own job changes. */
export const QueueRow = memo(function QueueRow({ entry, to, shown, onShow }: QueueRowProps) {
  const t = useT();
  const job = useJob(entry.jobId);
  const { file } = entry;
  const busy = entry.submitting || (job !== undefined && isActive(job));
  return (
    <li className="row" data-state={job?.state ?? (entry.error ? "failed" : "pending")} data-shown={shown || undefined}>
      <div className="row-main">
        <FormatBadge format={job?.state === "done" ? job.to : entry.format} />
        <button type="button" className="row-text" aria-label={t.convert.selectForPreview(file.name)} aria-pressed={shown} onClick={() => onShow(entry.id)}>
          <FileName name={job?.state === "done" && job.outputs.length === 1 ? fileName(job.outputs[0]) : file.name} />
          <small>
            <span>{formatBytes(file.size, t)}</span>
            <span className="row-folder">{parentFolder(file.path)}</span>
          </small>
        </button>
        {job ? <JobStatus job={job} /> : entry.submitting ? <span className="status">{t.jobs.queued}</span> : <FormatBadge format={to} size="s" />}
        <span className="row-actions">
          {job && job.state !== "cancelled" ? <JobActions job={job} /> : null}
          {busy ? null : <IconButton icon={job?.state === "done" ? X : Trash2} size={16} label={`${t.common.remove}: ${file.name}`} onClick={() => removeEntry(entry.id)} />}
        </span>
      </div>
      {job ? <JobError job={job} /> : entry.error ? <ErrorText error={entry.error} /> : null}
      {job ? <JobProgress job={job} /> : null}
    </li>
  );
});
