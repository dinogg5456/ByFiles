import { Undo2 } from "lucide-react";
import { useRef, useState, type PointerEvent } from "react";
import { useT } from "../i18n";
import { addPoint, strokePath, strokesBounds, type Point, type Stroke } from "../lib/signature";
import { signatureFromStrokes, type Signature } from "../state/signature";
import { Button, Segmented } from "./controls";
import { Dialog } from "./Dialog";

const INKS = { black: "#0a0a0a", blue: "#1c3f94" };
const PEN = 3.2;

export function SignatureDialog({ onUse, onClose }: { onUse: (signature: Signature) => void; onClose: () => void }) {
  const t = useT();
  const [strokes, setStrokes] = useState<Stroke[]>([]);
  const [ink, setInk] = useState<keyof typeof INKS>("black");
  const drawing = useRef(false);
  const undo = () => setStrokes((all) => all.slice(0, -1));

  function points(event: PointerEvent<SVGSVGElement>): Point[] {
    const { left, top } = event.currentTarget.getBoundingClientRect();
    const samples = event.nativeEvent.getCoalescedEvents();
    return (samples.length ? samples : [event.nativeEvent]).map((sample) => [sample.clientX - left, sample.clientY - top]);
  }
  const extend = (event: PointerEvent<SVGSVGElement>) => {
    if (!drawing.current) return;
    const added = points(event);
    setStrokes((all) => all.with(-1, added.reduce(addPoint, all.at(-1)!)));
  };

  function use() {
    const bounds = strokesBounds(strokes, PEN);
    if (bounds) onUse(signatureFromStrokes(strokes.map(strokePath), bounds, INKS[ink], PEN));
  }

  return (
    <Dialog
      title={t.sign.draw}
      wide
      onClose={onClose}
      onSubmit={use}
      footer={
        <>
          <Button kind="quiet" icon={Undo2} disabled={strokes.length === 0} onClick={undo}>
            {t.sign.undo}
          </Button>
          <Button kind="quiet" disabled={strokes.length === 0} onClick={() => setStrokes([])}>
            {t.sign.clear}
          </Button>
          <span className="spacer" />
          <Button onClick={onClose}>{t.common.cancel}</Button>
          <Button kind="main" type="submit" disabled={strokes.length === 0}>
            {t.sign.use}
          </Button>
        </>
      }
    >
      <div className="pad-top">
        <p className="muted">{t.sign.padHint}</p>
        <Segmented label={t.sign.ink} value={ink} choices={(["black", "blue"] as const).map((value) => ({ value, label: t.sign.inks[value] }))} onChange={setInk} />
      </div>
      <svg
        className="signature-pad"
        role="img"
        aria-label={t.sign.yours}
        fill="none"
        stroke={INKS[ink]}
        strokeWidth={PEN}
        strokeLinecap="round"
        strokeLinejoin="round"
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          event.currentTarget.setPointerCapture(event.pointerId);
          drawing.current = true;
          const first = points(event).at(-1)!;
          setStrokes((all) => [...all, [first]]);
        }}
        onPointerMove={extend}
        onPointerUp={() => (drawing.current = false)}
        onPointerCancel={() => (drawing.current = false)}
      >
        <line className="signature-line" x1="8%" x2="92%" y1="76%" y2="76%" />
        {strokes.map((stroke, i) => (
          <path key={i} d={strokePath(stroke)} />
        ))}
      </svg>
    </Dialog>
  );
}
