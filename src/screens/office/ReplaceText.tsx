import { ArrowRight, Eraser, FilePlus, Plus, X } from "lucide-react";
import { memo, useEffect, useMemo, useState } from "react";
import { Button, Field, IconButton } from "../../components/controls";
import { DropZone } from "../../components/DropZone";
import { FileName } from "../../components/FileName";
import { FormatBadge } from "../../components/FormatBadge";
import { useT } from "../../i18n";
import type { FileInfo, ReplaceCount, ReplaceRule } from "../../lib/api";
import { backend } from "../../lib/backend";
import { Results, useRuns } from "./Results";
import { LOADING, useFileList, useScan, type Known } from "./SheetFiles";
import { ruleProblem, usableRules } from "./SheetLogic";
import { ReadError, SheetRunBar } from "./SheetParts";

interface Draft extends ReplaceRule { id: number }
let nextId = 1;
const draft = (): Draft => ({ id: nextId++, find: "", replace: "", matchCase: false, wholeWord: false });
const NOTHING: string[] = [];
const PAUSE = 350;
const countIn = (path: string, rules: ReplaceRule[]) => backend.countMatches(path, rules);

/** The rules worth searching, the same object until they mean something else, a moment after the last key. */
function useSettledRules(drafts: Draft[]): { rules: ReplaceRule[]; isSettled: boolean } {
  const text = JSON.stringify(usableRules(drafts).map(({ find, replace, matchCase, wholeWord }) => ({ find, replace, matchCase, wholeWord })));
  const [settled, setSettled] = useState(text);
  useEffect(() => {
    const timer = window.setTimeout(() => setSettled(text), PAUSE);
    return () => window.clearTimeout(timer);
  }, [text]);
  const rules = useMemo(() => JSON.parse(settled) as ReplaceRule[], [settled]);
  return { rules, isSettled: settled === text };
}

export default function ReplaceText() {
  const t = useT();
  const r = t.sheetTools.replace;
  const { ids, run } = useRuns();
  const { files, pick, remove, clear } = useFileList("office", (path) => refresh(path));
  const [drafts, setDrafts] = useState(() => [draft()]);
  const { rules, isSettled } = useSettledRules(drafts);
  const paths = useMemo(() => files.map((file) => file.path), [files]);
  const { answers, refresh } = useScan(3, countIn, rules.length > 0 ? paths : NOTHING, rules);

  if (files.length === 0)
    return (
      <>
        <Results ids={ids} />
        <DropZone title={r.drop} action={t.common.chooseFiles} icon={FilePlus} formats={["xlsx", "docx", "pptx"]} onPick={pick} />
      </>
    );

  const known = files.map((file) => answers[file.path]);
  const isCounting = !isSettled || (rules.length > 0 && known.some((answer) => answer?.input !== rules));
  const found = files.filter((_, i) => known[i]?.known.state === "ready" && known[i].known.value.count > 0);
  const total = known.reduce((sum, answer) => sum + (answer?.known.state === "ready" ? answer.known.value.count : 0), 0);
  const problem =
    drafts.every((rule) => rule.find === "") ? r.problem.find
    : drafts.some((_, i) => ruleProblem(drafts, i) !== null) ? r.problem.rules
    : isCounting ? r.problem.counting
    : found.length === 0 ? r.problem.none
    : null;
  const hasRules = rules.length > 0;
  const left = files.length - found.length;

  const change = (id: number, part: Partial<ReplaceRule>) => setDrafts((all) => all.map((rule) => (rule.id === id ? { ...rule, ...part } : rule)));
  return (
    <>
      <Results ids={ids} />
      <div className="tool-split">
        <div className="tool-side replace-side">
          {drafts.map((rule, i) => (
            <Rule key={rule.id} rule={rule} index={i + 1} problem={ruleProblem(drafts, i)} isOnly={drafts.length === 1} isNew={i > 0} onChange={(part) => change(rule.id, part)} onRemove={() => setDrafts((all) => all.filter((other) => other !== rule))} />
          ))}
          <Button kind="quiet" icon={Plus} className="add-rule" onClick={() => setDrafts([...drafts, draft()])}>
            {r.add}
          </Button>
        </div>
        <div className="replace-files">
          <div className="tool-bar">
            <span className="replace-summary" role="status">
              {!hasRules ? t.common.files(files.length) : isCounting ? r.counting : r.summary(total, found.length)}
            </span>
            <span className="spacer" />
            <Button kind="quiet" icon={Eraser} title={r.clearList} onClick={clear}>
              {r.clearList}
            </Button>
            <Button icon={FilePlus} onClick={pick}>
              {t.sheetTools.addFiles}
            </Button>
          </div>
          <div className="tool-scroll">
            {hasRules ? null : <p className="replace-hint muted">{r.typeFirst}</p>}
            <ul className="rows">
              {files.map((file, i) => (
                <FileMatches key={file.path} file={file} known={!hasRules ? null : (known[i]?.known ?? LOADING)} isStale={isCounting && known[i]?.input !== rules} onRemove={remove} onRetry={refresh} />
              ))}
            </ul>
          </div>
        </div>
      </div>
      <SheetRunBar label={r.action(problem ? 0 : found.length)} problem={problem} note={r.note(left)} onRun={() => void run({ kind: "replaceText", rules }, found.map((file) => [file.path]))} />
    </>
  );
}

interface RuleProps { rule: Draft; index: number; problem: ReturnType<typeof ruleProblem>; isOnly: boolean; isNew: boolean; onChange: (part: Partial<ReplaceRule>) => void; onRemove: () => void }
function Rule({ rule, index, problem, isOnly, isNew, onChange, onRemove }: RuleProps) {
  const t = useT();
  const r = t.sheetTools.replace;
  return (
    <fieldset className="replace-rule">
      <legend className={isOnly ? "sr-only" : undefined}>{r.rule(index)}</legend>
      {isOnly ? null : <IconButton icon={X} size={16} className="rule-remove" label={r.remove(index)} onClick={onRemove} />}
      <Field label={r.find} error={problem ? r.ruleProblems[problem] : null}>
        {(ids) => <input {...ids} className="input" autoFocus={isNew} spellCheck={false} autoComplete="off" placeholder={r.findExample} value={rule.find} onChange={(event) => onChange({ find: event.target.value })} />}
      </Field>
      <Field label={r.with}>
        {(ids) => <input {...ids} className="input" spellCheck={false} autoComplete="off" placeholder={r.withExample} value={rule.replace} onChange={(event) => onChange({ replace: event.target.value })} />}
      </Field>
      <div className="rule-options">
        <Button aria-pressed={rule.matchCase} onClick={() => onChange({ matchCase: !rule.matchCase })}>
          {r.matchCase}
        </Button>
        <Button aria-pressed={rule.wholeWord} onClick={() => onChange({ wholeWord: !rule.wholeWord })}>
          {r.wholeWord}
        </Button>
      </div>
    </fieldset>
  );
}

interface FileMatchesProps { file: FileInfo; known: Known<ReplaceCount> | null; isStale: boolean; onRemove: (path: string) => void; onRetry: (path: string) => void }
const FileMatches = memo(function FileMatches({ file, known, isStale, onRemove, onRetry }: FileMatchesProps) {
  const t = useT();
  const r = t.sheetTools.replace;
  const answer = known?.state === "ready" ? known.value : null;
  return (
    <li className="row match-row" data-out={(answer?.count === 0 && !isStale) || undefined}>
      <div className="row-main">
        <FormatBadge format={file.format!} />
        <span className="row-text">
          <FileName name={file.name} />
          {known?.state === "failed" ? <ReadError error={known.error} name={file.name} onRetry={() => onRetry(file.path)} /> : null}
        </span>
        <span className="match-count" data-stale={isStale || undefined}>
          {known === null || known.state === "failed" ? null : answer === null ? r.counting : answer.count === 0 ? `${r.none}, ${r.leftOut}` : r.matches(answer.count)}
        </span>
        <IconButton icon={X} label={`${t.common.remove}: ${file.name}`} onClick={() => onRemove(file.path)} />
      </div>
      {answer && answer.count > 0 ? (
        <ul className="match-samples" data-stale={isStale || undefined}>
          {answer.samples.map((sample, i) => (
            <li key={i}>
              {sample.before}
              <span className="sr-only"> {r.was} </span>
              <del>{sample.found}</del>
              <ArrowRight size={12} strokeWidth={2.4} aria-hidden />
              <span className="sr-only"> {r.is} </span>
              {sample.replaced ? <ins>{sample.replaced}</ins> : <span className="change-empty">{r.deleted}</span>}
              {sample.after}
            </li>
          ))}
          {answer.count > answer.samples.length ? <li className="muted">{r.moreMatches(answer.count - answer.samples.length)}</li> : null}
        </ul>
      ) : null}
    </li>
  );
});
