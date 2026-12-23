import { memo, useEffect, useRef, useState } from "react";
import { usePreview } from "../state/previews";

const THUMB_WIDTH = 260;

/** Asks for its image only when it is about to be seen. */
export const PageThumb = memo(function PageThumb({ path, page, ratio, turn = 0 }: { path: string; page: number; /** width / height */ ratio: number; turn?: number }) {
  const ref = useRef<HTMLSpanElement>(null);
  const [near, setNear] = useState(false);
  useEffect(() => {
    const observer = new IntersectionObserver(([entry]) => setNear(entry.isIntersecting), { rootMargin: "300px" });
    observer.observe(ref.current!);
    return () => observer.disconnect();
  }, []);
  const result = usePreview(near ? path : null, page, THUMB_WIDTH);
  return (
    <span ref={ref} className="thumb" style={{ aspectRatio: ratio }}>
      {result.state === "ready" ? <img src={result.preview.dataUrl} alt="" draggable={false} style={turn ? { transform: `rotate(${turn}deg) scale(${turn % 180 ? Math.min(ratio, 1 / ratio) : 1})` } : undefined} /> : null}
    </span>
  );
});

export { THUMB_WIDTH };
