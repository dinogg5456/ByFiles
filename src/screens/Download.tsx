import { ArrowDownToLine, RefreshCw, RotateCw, Scissors, Search, X } from "lucide-react";
import { useEffect, useEffectEvent, useId, useRef, useState, type FormEvent } from "react";
import { Button, IconButton, RadioList } from "../components/controls";
import { ErrorText } from "../components/ErrorText";
import { FormatBadge } from "../components/FormatBadge";
import { JobLine } from "../components/JobParts";
import { useT } from "../i18n";
import type { LinkItem, LinkTarget } from "../lib/api";
import { backend, toApiError } from "../lib/backend";
import { canDownload, firstChoice, readCut, requestsFor, splitLinks, type Cut, type Look } from "../lib/links";
import { formatTime } from "../lib/time";
import { outputDirStore } from "../state/convert";
import { addJobs } from "../state/jobs";
import { settingsStore } from "../state/settings";
import { notify, notifyError, screenStore } from "../state/ui";
import { OutputMenu } from "./OutputMenu";

const HEIGHTS = ["best", "1080", "720", "480"];
const RATES = ["320", "192", "128"];
let nextLook = 1;

export default function DownloadScreen() {
  const t = useT();
  /** undefined while asking. */
  const [version, setVersion] = useState<string | null>();
  const [installing, setInstalling] = useState<number | null>(null);
  const [looks, setLooks] = useState<Look[]>([]);
  const [kind, setKind] = useState<"mp4" | "mp3">("mp4");
  const [height, setHeight] = useState("1080");
  const [kbps, setKbps] = useState("192");
  const [results, setResults] = useState<number[]>([]);

  useEffect(() => {
    backend.linkTools().then(setVersion, (error) => {
      setVersion(null);
      notifyError(error);
    });
  }, []);

  async function install() {
    setInstalling(0);
    const stop = await backend.onLinkTools(setInstalling);
    try {
      const now = await backend.installLinkTools();
      if (version) notify(now === version ? t.links.upToDate : t.links.updated(now));
      setVersion(now);
    } catch (error) {
      notifyError(error);
    } finally {
      stop();
      setInstalling(null);
    }
  }

  const change = (id: number, update: (look: Look) => Partial<Look>) => setLooks((list) => list.map((look) => (look.id === id ? { ...look, ...update(look) } : look)));
  async function see(id: number, url: string) {
    try {
      const found = await backend.lookLink(url);
      change(id, () => ({ state: "ready", found, chosen: firstChoice(found) }));
    } catch (error) {
      change(id, () => ({ state: "failed", error: toApiError(error) }));
    }
  }
  function add(links: string[]) {
    const fresh = links.filter((url) => !looks.some((look) => look.url === url)).map((url): Look => ({ id: nextLook++, url, state: "looking", error: null, found: null, chosen: new Set(), cuts: {} }));
    setLooks((list) => [...fresh, ...list]);
    // Two at a time: many at once look like a robot to the sites.
    const waiting = [...fresh];
    const next = async (): Promise<void> => {
      const look = waiting.shift();
      if (!look) return;
      await see(look.id, look.url);
      return next();
    };
    void next();
    void next();
  }
  const again = (look: Look) => {
    change(look.id, () => ({ state: "looking", error: null }));
    void see(look.id, look.url);
  };

  const target: LinkTarget = kind === "mp4" ? { kind, height: height === "best" ? null : Number(height) } : { kind, kbps: Number(kbps) };
  const requests = requestsFor(looks, target);
  const count = looks.reduce((sum, look) => sum + look.chosen.size, 0);

  async function run() {
    if (!requests?.length) return;
    try {
      const jobs = await backend.enqueueLinks(requests, outputDirStore.get() ?? settingsStore.get().outputDir);
      addJobs(jobs);
      setResults((current) => [...jobs.map((job) => job.id), ...current].slice(0, 100));
      // A list stays, to go on picking from it.
      setLooks((list) => list.filter((look) => !(look.state === "ready" && look.found && look.chosen.size === look.found.items.length)).map((look) => (look.chosen.size ? { ...look, chosen: new Set(), cuts: {} } : look)));
    } catch (error) {
      notifyError(error);
    }
  }

  if (version === undefined) return <div />;
  if (version === null) return <Setup progress={installing} onInstall={() => void install()} />;
  return (
    <div className="ocr">
      <div className="ocr-main">
        <header className="page-head">
          <div>
            <h1>{t.links.title}</h1>
            <p>{t.links.body}</p>
          </div>
        </header>
        <LinkField onLinks={add} />
        {looks.length ? (
          <div className="looks">
            {looks.map((look) => (
              <LookView key={look.id} look={look} onChange={(update) => change(look.id, update)} onRetry={() => again(look)} onRemove={() => setLooks((list) => list.filter((other) => other.id !== look.id))} />
            ))}
          </div>
        ) : results.length ? null : (
          <div className="hint-box links-empty">
            <span className="dropzone-sheets" aria-hidden>
              <FormatBadge format="mp3" size="l" />
              <FormatBadge format="mp4" size="l" />
              <FormatBadge format="mp3" size="l" />
            </span>
            <p>
              {t.links.empty} {t.links.emptyHint}
            </p>
          </div>
        )}
        {results.length ? (
          <section className="results">
            <h2>{t.links.results}</h2>
            <ul className="rows">
              {results.map((id) => (
                <JobLine key={id} id={id} />
              ))}
            </ul>
          </section>
        ) : null}
      </div>
      <aside className="ocr-side">
        <Kinds value={kind} onChange={setKind} />
        {kind === "mp4" ? (
          <RadioList label={t.links.quality} value={height} onChange={setHeight} choices={HEIGHTS.map((id) => ({ value: id, label: t.links.heights[id][0], hint: t.links.heights[id][1] }))} />
        ) : (
          <RadioList label={t.links.quality} value={kbps} onChange={setKbps} choices={RATES.map((id) => ({ value: id, label: t.links.rates[id][0], hint: t.links.rates[id][1] }))} />
        )}
        <div className="links-engine">
          <span>
            {t.links.engine}
            <small>{t.links.version(version)}</small>
          </span>
          <Button icon={RefreshCw} disabled={installing !== null} onClick={() => void install()}>
            {installing === null ? t.links.update : t.links.updating(Math.floor(installing * 100))}
          </Button>
        </div>
      </aside>
      <footer className="action-bar">
        <OutputMenu besideOriginal={t.links.downloads} />
        <span className="spacer" />
        <Button kind="main" className="btn-big" icon={ArrowDownToLine} disabled={!requests?.length} onClick={() => void run()}>
          {count ? t.links.start(count) : t.links.startNone}
        </Button>
      </footer>
    </div>
  );
}

function Setup({ progress, onInstall }: { progress: number | null; onInstall: () => void }) {
  const t = useT();
  const percent = Math.floor((progress ?? 0) * 100);
  return (
    <div className="screen">
      <div className="links-setup">
        <h1>{t.links.setupTitle}</h1>
        <p>{t.links.setupBody}</p>
        <dl>
          {t.links.setupPoints.map(([title, text]) => (
            <div key={title}>
              <dt>{title}</dt>
              <dd>{text}</dd>
            </div>
          ))}
        </dl>
        <Button kind="main" className="btn-big" icon={ArrowDownToLine} disabled={progress !== null} onClick={onInstall}>
          {progress === null ? t.links.install : t.links.installing(percent)}
        </Button>
        {progress === null ? null : <progress aria-label={t.links.installing(percent)} max={1} value={progress} />}
      </div>
    </div>
  );
}

function LinkField({ onLinks }: { onLinks: (links: string[]) => void }) {
  const t = useT();
  const id = useId();
  const [text, setText] = useState("");
  const [wrong, setWrong] = useState(false);
  function send(value: string) {
    const links = splitLinks(value);
    setWrong(links.length === 0);
    if (links.length === 0) return;
    setText("");
    onLinks(links);
  }
  const onPaste = useEffectEvent((event: ClipboardEvent) => {
    if (screenStore.get() !== "download" || document.querySelector("dialog[open]")) return;
    if (event.target instanceof HTMLElement && event.target.closest("input, textarea") && event.target.id !== id) return;
    const pasted = event.clipboardData?.getData("text") ?? "";
    // Pasting links is already asking for them; other text goes to the field as usual.
    if (splitLinks(pasted).length === 0) return;
    event.preventDefault();
    send(pasted);
  });
  useEffect(() => {
    const listener = (event: ClipboardEvent) => onPaste(event);
    window.addEventListener("paste", listener);
    return () => window.removeEventListener("paste", listener);
  }, []);
  return (
    <form
      className="link-field"
      onSubmit={(event: FormEvent) => {
        event.preventDefault();
        send(text);
      }}
    >
      <label className="sr-only" htmlFor={id}>
        {t.links.field}
      </label>
      <input
        id={id}
        className="input"
        value={text}
        placeholder={t.links.placeholder}
        autoComplete="off"
        spellCheck={false}
        aria-invalid={wrong}
        aria-describedby={wrong ? `${id}-note` : undefined}
        onChange={(event) => {
          setText(event.target.value);
          setWrong(false);
        }}
      />
      <Button type="submit" kind="main" icon={Search}>
        {t.links.look}
      </Button>
      {wrong ? (
        <p id={`${id}-note`} className="field-error">
          {t.links.noLinks}
        </p>
      ) : null}
    </form>
  );
}

interface LookViewProps { look: Look; onChange: (update: (look: Look) => Partial<Look>) => void; onRetry: () => void; onRemove: () => void }
function LookView({ look, onChange, onRetry, onRemove }: LookViewProps) {
  const t = useT();
  const { found, chosen } = look;
  if (!found)
    return (
      <section className="look" aria-busy={look.state === "looking"}>
        <div className="video">
          <span className="video-picture" data-waiting={look.state === "looking" || undefined} />
          <span className="video-text">
            <b>{look.state === "looking" ? t.links.looking : look.url}</b>
            {look.state === "looking" ? <small>{look.url}</small> : look.error ? <ErrorText error={look.error} /> : null}
          </span>
          {look.state === "failed" ? <IconButton icon={RotateCw} label={`${t.common.retry}: ${look.url}`} onClick={onRetry} /> : null}
          <IconButton icon={X} label={`${t.common.remove}: ${look.url}`} onClick={onRemove} />
        </div>
      </section>
    );
  const possible = found.items.flatMap((item, i) => (canDownload(item) ? [i] : []));
  const all = chosen.size === possible.length;
  const toggle = (i: number) =>
    onChange((now) => {
      const next = new Set(now.chosen);
      if (!next.delete(i)) next.add(i);
      return { chosen: next };
    });
  return (
    <section className="look">
      {found.list ? (
        <header>
          <h2>{found.title}</h2>
          <small>
            {t.links.chosenOf(chosen.size, found.items.length)} {found.more ? t.links.onlyFirst(found.items.length) : null}
          </small>
          <Button kind="quiet" onClick={() => onChange(() => ({ chosen: new Set(all ? [] : possible) }))}>
            {all ? t.links.chooseNone : t.links.chooseAll}
          </Button>
          <IconButton icon={X} label={`${t.common.remove}: ${found.title}`} onClick={onRemove} />
        </header>
      ) : null}
      <ul>
        {found.items.map((item, i) => (
          <Video
            key={i}
            item={item}
            chosen={chosen.has(i)}
            cut={look.cuts[i]}
            onToggle={found.list ? () => toggle(i) : undefined}
            onRemove={found.list ? undefined : onRemove}
            onCut={(cut) =>
              onChange((now) => {
                const { [i]: _, ...rest } = now.cuts;
                return { cuts: cut ? { ...rest, [i]: cut } : rest };
              })
            }
          />
        ))}
      </ul>
    </section>
  );
}

interface VideoProps { item: LinkItem; chosen: boolean; cut: Cut | undefined; onToggle?: () => void; onRemove?: () => void; onCut: (cut: Cut | null) => void }
function Video({ item, chosen, cut, onToggle, onRemove, onCut }: VideoProps) {
  const t = useT();
  const { problem } = readCut(cut, item.duration);
  const facts = item.live ? [t.links.live] : [item.author, item.height ? t.links.upTo(item.height) : null].filter(Boolean);
  return (
    <li>
      <div className="video" data-off={!canDownload(item) || undefined}>
        <label className="video-pick">
          {onToggle ? <input type="checkbox" checked={chosen} disabled={!canDownload(item)} onChange={onToggle} /> : null}
          <Picture url={item.thumbnail} duration={item.duration} />
          <span className="video-text">
            <b>{item.title}</b>
            <small>{facts.join(" · ")}</small>
          </span>
        </label>
        {chosen ? <IconButton icon={Scissors} label={`${t.links.cut}: ${item.title}`} aria-pressed={cut !== undefined} onClick={() => onCut(cut ? null : { from: "", to: "" })} /> : null}
        {onRemove ? <IconButton icon={X} label={`${t.common.remove}: ${item.title}`} onClick={onRemove} /> : null}
      </div>
      {chosen && cut ? (
        <div className="video-cut">
          {(["from", "to"] as const).map((side) => (
            <label key={side}>
              {side === "from" ? t.links.cutFrom : t.links.cutTo}
              <input
                className="input"
                value={cut[side]}
                aria-invalid={problem !== null}
                placeholder={side === "from" ? t.links.cutPlaceholder : item.duration ? formatTime(Math.floor(item.duration)) : t.links.cutEnd}
                onChange={(event) => onCut({ ...cut, [side]: event.target.value })}
              />
            </label>
          ))}
          <p className={problem ? "field-error" : "field-hint"}>{problem ? t.links.cutProblems[problem] : t.links.cutNote}</p>
        </div>
      ) : null}
    </li>
  );
}

const pictures = new Map<string, Promise<string>>();
function Picture({ url, duration }: { url: string | null; duration: number | null }) {
  const ref = useRef<HTMLSpanElement>(null);
  const [data, setData] = useState<string>();
  useEffect(() => {
    if (!url) return;
    let live = true;
    // Only those in view: a list may have two hundred.
    const watcher = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return;
      watcher.disconnect();
      let picture = pictures.get(url);
      if (!picture) pictures.set(url, (picture = backend.linkThumbnail(url)));
      picture.then(
        (value) => live && setData(value),
        () => pictures.delete(url),
      );
    });
    watcher.observe(ref.current!);
    return () => {
      live = false;
      watcher.disconnect();
    };
  }, [url]);
  return (
    <span className="video-picture" ref={ref}>
      {data ? <img src={data} alt="" /> : null}
      {duration ? <time>{formatTime(Math.floor(duration))}</time> : null}
    </span>
  );
}

function Kinds({ value, onChange }: { value: "mp4" | "mp3"; onChange: (value: "mp4" | "mp3") => void }) {
  const t = useT();
  const name = useId();
  return (
    <fieldset className="output-cards">
      <legend>{t.links.saveAs}</legend>
      {(["mp4", "mp3"] as const).map((id) => (
        <label key={id}>
          <input type="radio" name={name} checked={id === value} onChange={() => onChange(id)} />
          <FormatBadge format={id} />
          <span>
            {t.links.kinds[id][0]}
            <small>{t.links.kinds[id][1]}</small>
          </span>
        </label>
      ))}
    </fieldset>
  );
}
