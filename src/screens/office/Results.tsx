import { useState } from "react";
import { JobLine } from "../../components/JobParts";
import { useT } from "../../i18n";
import type { Job, OfficeTool } from "../../lib/api";
import { backend } from "../../lib/backend";
import { currentOutputDir } from "../../state/convert";
import { addJobs } from "../../state/jobs";
import { notifyError } from "../../state/ui";

/** Starts jobs and remembers them for <Results>. Each target is the list of inputs of one job. */
export function useRuns() {
  const [ids, setIds] = useState<number[]>([]);
  async function run(tool: OfficeTool, targets: string[][]) {
    try {
      const outputDir = currentOutputDir();
      const jobs: Job[] = await Promise.all(targets.map((inputs) => backend.runOfficeTool({ inputs, tool }, outputDir)));
      addJobs(jobs);
      setIds((all) => [...jobs.map((job) => job.id), ...all].slice(0, 50));
    } catch (error) {
      notifyError(error);
    }
  }
  return { ids, run };
}

export function Results({ ids }: { ids: number[] }) {
  const t = useT();
  if (ids.length === 0) return null;
  return (
    <div className="results">
      <h2>{t.office.results}</h2>
      <ul className="rows">
        {ids.map((id) => (
          <JobLine key={id} id={id} />
        ))}
      </ul>
    </div>
  );
}
