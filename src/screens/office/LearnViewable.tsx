// Pages of any document: Word files become a temporary PDF the first time they are looked at.
import { useEffect, useState, type CSSProperties } from "react";
import { useT } from "../../i18n";
import type { ApiError, Area } from "../../lib/api";
import { backend, toApiError } from "../../lib/backend";
import { usePreview } from "../../state/previews";

const known = new Map<string, Promise<string>>();
function viewable(path: string): Promise<string> {
  let answer = known.get(path);
  if (!answer) {
    answer = backend.viewable(path);
    known.set(path, answer);
    // A failure is not kept: the next look tries again.
    answer.catch(() => known.delete(path));
  }
  return answer;
}

export type Viewable = { state: "loading" } | { state: "ready"; path: string } | { state: "failed"; error: ApiError };
export function useViewable(path: string | null): Viewable {
  const [answer, setAnswer] = useState<{ path: string; value: Viewable } | null>(null);
  useEffect(() => {
    if (path === null) return;
    let live = true;
    viewable(path).then(
      (ready) => live && setAnswer({ path, value: { state: "ready", path: ready } }),
      (error) => live && setAnswer({ path, value: { state: "failed", error: toApiError(error) } }),
    );
    return () => {
      live = false;
    };
  }, [path]);
  return answer && answer.path === path ? answer.value : { state: "loading" };
}

/** The piece of the page around an area, large enough to read. */
export function PageSlice({ path, area, found, name }: { path: string; area: Area; /** False when it only shows where the value should be. */ found: boolean; name: string }) {
  const t = useT();
  const view = useViewable(path);
  const page = usePreview(view.state === "ready" ? view.path : null, area.page, 1100);
  if (view.state === "failed" || page.state === "failed") return <p className="slice slice-none">{t.learn.extract.noPiece}</p>;
  if (page.state === "loading") return <span className="slice" data-loading />;
  const { dataUrl, width, height } = page.preview;
  const style = { "--ratio": width / height, "--ax": area.x, "--ay": area.y, "--aw": Math.max(area.width, 0.02), "--ah": Math.max(area.height, 0.008) } as CSSProperties;
  return (
    <span className="slice" data-expected={!found || undefined} style={style}>
      <span className="slice-page">
        <img src={dataUrl} alt={t.learn.extract.piece(name)} draggable={false} />
        <span className="slice-mark" />
      </span>
      {found ? null : <span className="slice-note">{t.learn.extract.expected}</span>}
    </span>
  );
}
