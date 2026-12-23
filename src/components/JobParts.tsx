// What a job looks like in a row, shared by the queue, PDF tools, OCR and watched folders.
import { ExternalLink, FolderOpen, KeyRound, RotateCw, X } from "lucide-react";
import { memo, useState, type CSSProperties, type ReactNode } from "react";
import { useT } from "../i18n";
import type { Job } from "../lib/api";
import { backend } from "../lib/backend";
import { formatLook } from "../lib/formats";
import { fileName } from "../lib/paths";
import { isActive, useJob } from "../state/jobs";
import { rememberPassword } from "../state/previews";
import { notifyError } from "../state/ui";
import { Button, IconButton } from "./controls";
import { PasswordDialog } from "./Dialog";
import { ErrorText } from "./ErrorText";
import { FileName } from "./FileName";
import { FormatBadge } from "./FormatBadge";

export function JobStatus({ job }: { job: Job }) {
  const t = useT();
  if (job.state === "running")
    return (
      <span className="status status-running">
        {t.jobs.stage[job.stage]} <b>{Math.floor(job.progress * 100)} %</b>
      </span>
    );
  if (job.state === "done" && job.stage === "alreadyOptimal") return <span className="status">{t.jobs.stage.alreadyOptimal}</span>;
  if (job.state === "done") return <span className="status status-done">{job.outputs.length > 1 ? t.jobs.outputs(job.outputs.length) : t.jobs.done}</span>;
  if (job.state === "failed") return <span className="status status-failed">{t.errors.title[job.errorCode ?? "failed"]}</span>;
  return <span className="status">{job.state === "queued" ? t.jobs.queued : t.jobs.cancelled}</span>;
}

export function JobActions({ job }: { job: Job }) {
  const t = useT();
  const [asking, setAsking] = useState(false);
  const run = (promise: Promise<void>) => void promise.catch(notifyError);
  if (isActive(job)) return <IconButton icon={X} label={`${t.jobs.cancel}: ${job.name}`} onClick={() => run(backend.cancel(job.id))} />;
  if (job.state === "done") {
    const first = job.outputs[0];
    if (!first) return null;
    return (
      <>
        {job.outputs.length === 1 ? (
          <Button kind="quiet" icon={ExternalLink} aria-label={`${t.jobs.open}: ${fileName(first)}`} title={t.jobs.open} onClick={() => run(backend.openPath(first))}>
            {t.preview.show}
          </Button>
        ) : null}
        <IconButton icon={FolderOpen} label={`${t.jobs.reveal}: ${fileName(first)}`} onClick={() => run(backend.revealPath(first))} />
      </>
    );
  }
  // The Word and Excel tools do not open protected files, so asking would lead nowhere.
  if (job.errorCode === "password" && !(job.tool && job.tool in t.office.jobs))
    return (
      <>
        <Button kind="main" icon={KeyRound} onClick={() => setAsking(true)}>
          {t.jobs.enterPassword}
        </Button>
        {asking ? (
          <PasswordDialog
            name={job.name}
            onClose={() => setAsking(false)}
            onSubmit={(password) => {
              setAsking(false);
              if (job.inputs.length === 1) rememberPassword(job.inputs[0], password);
              run(backend.retry(job.id, password));
            }}
          />
        ) : null}
      </>
    );
  return (
    <Button kind="quiet" icon={RotateCw} onClick={() => run(backend.retry(job.id))}>
      {t.common.retry}
    </Button>
  );
}

export function JobProgress({ job }: { job: Job }) {
  const t = useT();
  if (!isActive(job)) return null;
  return (
    <div className="row-progress" role="progressbar" aria-label={t.jobs.progressOf(job.name)} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.floor(job.progress * 100)}>
      <span style={{ transform: `scaleX(${job.progress})`, "--c": formatLook(job.to).color } as CSSProperties} />
    </div>
  );
}

export function JobError({ job }: { job: Job }) {
  return job.state === "failed" ? <ErrorText error={{ code: job.errorCode ?? "failed", detail: job.errorDetail ?? "" }} /> : null;
}

/** A self-contained row for a job outside the Convertir queue. */
export const JobLine = memo(function JobLine({ id, extra }: { id: number; extra?: ReactNode }) {
  const job = useJob(id);
  if (!job) return null;
  const single = job.state === "done" && job.outputs.length === 1 ? fileName(job.outputs[0]) : job.name;
  return (
    <li className="row" data-state={job.state}>
      <div className="row-main">
        <FormatBadge format={job.state === "done" ? job.to : job.from} />
        <span className="row-text">
          <FileName name={single} />
        </span>
        <JobStatus job={job} />
        <span className="row-actions">
          <JobActions job={job} />
          {extra}
        </span>
      </div>
      <JobError job={job} />
      <JobProgress job={job} />
    </li>
  );
});
