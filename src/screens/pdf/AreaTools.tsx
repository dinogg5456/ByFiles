// Tools that work on boxes over the page: sign, redact and crop.
import { ImageUp, PenLine, Plus } from "lucide-react";
import { useMemo, useState } from "react";
import { AreaEditor, AreaPages } from "../../components/AreaEditor";
import { Button, Field, RadioList, Stepper, Toggle } from "../../components/controls";
import { ConfirmDialog } from "../../components/Dialog";
import { pagesProblem } from "../../components/OptionsPanel";
import { SignatureDialog } from "../../components/SignaturePad";
import { useT } from "../../i18n";
import type { Area } from "../../lib/api";
import { boxFromSides, countByPage, fitBox, isCropped, MAX_CROP, moveBox, NO_CROP, onEveryPage, sidesFromBox, type Box, type Sides } from "../../lib/areas";
import { backend, platform } from "../../lib/backend";
import { formatPages, parsePages } from "../../lib/pages";
import { useStore } from "../../lib/store";
import { signatureFromPicture, signatureStore, type Signature } from "../../state/signature";
import { notify, notifyError } from "../../state/ui";
import type { PageToolProps } from "./PageTools";
import { RunBar } from "./RunBar";

const FREE = { min: 0.012 };

/** The boxes of a tool, on any page, and which one is selected. */
function useAreas() {
  const [areas, setAreas] = useState<Area[]>([]);
  const [selected, setSelected] = useState<number | null>(null);
  return {
    areas,
    selected,
    select: setSelected,
    replace(next: Area[], selection: number | null = null) {
      setAreas(next);
      setSelected(selection);
    },
    add(area: Area) {
      setAreas([...areas, area]);
      setSelected(areas.length);
    },
    change: (index: number, area: Area) => setAreas((all) => all.with(index, area)),
    remove(index: number) {
      setAreas(areas.toSpliced(index, 1));
      setSelected(null);
    },
  };
}

export function SignTool({ document, onRun }: PageToolProps) {
  const t = useT();
  const signature = useStore(signatureStore);
  const [page, setPage] = useState(1);
  const [drawing, setDrawing] = useState(false);
  const boxes = useAreas();
  const { areas } = boxes;
  const newBox = (ratio: number) => fitBox(ratio, document.ratio, 0.34, 0.16, 0.8);

  function use(next: Signature) {
    signatureStore.set(next);
    // Placed signatures stay where they are and take the new shape.
    if (areas.length) boxes.replace(areas.map((area) => ({ ...area, height: Math.min(1 - area.y, (area.width * document.ratio) / next.ratio) })), boxes.selected);
    else boxes.add({ page, ...newBox(next.ratio) });
  }
  async function change(source: string, clean: boolean) {
    const next = await signatureFromPicture(source, clean);
    if (next) use(next);
    else notify(t.sign.emptyImage);
  }
  async function load() {
    try {
      const [path] = await platform.pickFiles({ title: t.sign.load, multiple: false, filter: { name: t.sign.imageFiles, extensions: ["png", "jpg", "jpeg"] } });
      if (path) await change((await backend.preview(path, 1, 1600)).dataUrl, true);
    } catch (error) {
      notifyError(error);
    }
  }
  function placeHere() {
    const last = areas[boxes.selected ?? areas.length - 1];
    const taken = areas.filter((area) => area.page === page).length;
    // A second one on the same page is nudged so it does not hide the first.
    boxes.add({ ...moveBox(last ?? newBox(signature!.ratio), taken * 0.04, taken * -0.05), page });
  }
  const current = areas[boxes.selected ?? areas.findLastIndex((area) => area.page === page)];

  return (
    <>
      <div className="tool-split">
        <div className="tool-side">
          <section className="field" aria-label={t.sign.yours}>
            <h2>{t.sign.yours}</h2>
            {signature ? (
              <div className="signature-card">
                <img src={signature.image} alt={t.sign.yours} />
              </div>
            ) : null}
            <Button kind={signature ? "plain" : "main"} icon={PenLine} onClick={() => setDrawing(true)}>
              {signature ? t.sign.drawAgain : t.sign.draw}
            </Button>
            <Button icon={ImageUp} onClick={() => void load()}>
              {t.sign.load}
            </Button>
            {signature?.source ? (
              <div className="toggle-row">
                <span>{t.sign.whiteBackground}</span>
                <Toggle label={t.sign.whiteBackground} checked={signature.cleaned} onChange={(clean) => void change(signature.source!, clean).catch(notifyError)} />
              </div>
            ) : null}
            <p className="field-hint">{t.sign.memory}</p>
          </section>
          {signature ? (
            <section className="field" aria-label={t.sign.where}>
              <h2>{t.sign.where}</h2>
              {areas.length ? <p className="muted">{t.sign.placedOn(countByPage(areas).length, document.pages)}</p> : null}
              <Button icon={Plus} onClick={placeHere}>
                {t.sign.placeHere}
              </Button>
              {document.pages > 1 && current ? (
                <>
                  <Button onClick={() => boxes.replace(onEveryPage(current, document.pages), page - 1)}>{t.sign.everyPage}</Button>
                  <Button onClick={() => boxes.replace([{ ...current, page }], 0)}>{t.sign.onlyHere}</Button>
                </>
              ) : null}
              <Button
                kind="quiet"
                onClick={() => {
                  signatureStore.set(null);
                  boxes.replace([]);
                }}
              >
                {t.sign.forget}
              </Button>
            </section>
          ) : null}
        </div>
        <AreaEditor
          document={document}
          page={page}
          onPage={setPage}
          areas={signature ? areas : []}
          selected={boxes.selected}
          onSelect={boxes.select}
          onChange={boxes.change}
          onRemove={boxes.remove}
          rules={{ min: 0.03 }}
          pictureRatio={signature?.ratio}
          label={() => t.sign.area(page)}
          areaClass="area-sign"
        >
          {signature ? <img src={signature.image} alt="" draggable={false} /> : null}
        </AreaEditor>
      </div>
      <RunBar
        label={t.pdf.action.sign}
        problem={signature === null ? t.sign.needSignature : areas.length === 0 ? t.sign.needPlace : null}
        onRun={() => {
          if (signature) onRun({ kind: "sign", image: signature.image, areas });
        }}
      />
      {drawing ? (
        <SignatureDialog
          onClose={() => setDrawing(false)}
          onUse={(next) => {
            setDrawing(false);
            use(next);
          }}
        />
      ) : null}
    </>
  );
}

export function RedactTool({ document, onRun }: PageToolProps) {
  const t = useT();
  const [page, setPage] = useState(1);
  const [solid, setSolid] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const boxes = useAreas();
  const { areas } = boxes;
  const pages = countByPage(areas).map(([number]) => number);
  return (
    <>
      <div className="tool-split">
        <div className="tool-side">
          <p>{t.redact.how}</p>
          <Button icon={Plus} onClick={() => boxes.add({ page, x: 0.3, y: 0.46, width: 0.4, height: 0.05 })}>
            {t.redact.add}
          </Button>
          <div className="toggle-row">
            <span>{t.redact.solid}</span>
            <Toggle label={t.redact.solid} checked={solid} onChange={setSolid} />
          </div>
          <section className="field" aria-label={t.redact.boxes}>
            <h2>{t.redact.boxes}</h2>
            {areas.length ? (
              <>
                <AreaPages areas={areas} page={page} onPage={setPage} />
                <Button kind="quiet" onClick={() => boxes.replace([])}>
                  {t.redact.clear}
                </Button>
              </>
            ) : (
              <p className="muted">{t.redact.none}</p>
            )}
          </section>
        </div>
        <AreaEditor
          document={document}
          page={page}
          onPage={setPage}
          areas={areas}
          selected={boxes.selected}
          onSelect={boxes.select}
          onChange={boxes.change}
          onRemove={boxes.remove}
          onDraw={(box) => boxes.add({ page, ...box })}
          rules={FREE}
          label={(index) => t.redact.area(index + 1, page)}
          areaClass={solid ? "area-redact area-solid" : "area-redact"}
        />
      </div>
      <RunBar label={t.pdf.action.redact} problem={areas.length ? null : t.redact.need} onRun={() => setConfirming(true)} />
      {confirming ? (
        <ConfirmDialog
          title={t.redact.confirmTitle}
          body={t.redact.confirmBody(areas.length, pages.length)}
          note={t.redact.confirmImages(formatPages(pages).replaceAll(",", ", "), pages.length)}
          cancel={t.redact.review}
          confirm={t.pdf.action.redact}
          onClose={() => setConfirming(false)}
          onConfirm={() => {
            setConfirming(false);
            onRun({ kind: "redact", areas });
          }}
        />
      ) : null}
    </>
  );
}

type CropPages = "all" | "current" | "some";
const SIDES = ["top", "bottom", "left", "right"] as const;

export function CropTool({ document, onRun }: PageToolProps) {
  const t = useT();
  const [page, setPage] = useState(1);
  const [sides, setSides] = useState<Sides>(NO_CROP);
  const [selected, setSelected] = useState<number | null>(0);
  const [where, setWhere] = useState<CropPages>("all");
  const [text, setText] = useState("1");
  const parsed = useMemo(() => parsePages(text, document.pages), [text, document.pages]);
  const wrong = where === "some" && !parsed.ok ? pagesProblem(parsed, t, document.pages) : null;
  const frame = boxFromSides(sides);
  return (
    <>
      <div className="tool-split">
        <div className="tool-side">
          <p>{t.crop.how}</p>
          <fieldset className="sides">
            <legend>{t.crop.sides}</legend>
            {SIDES.map((side) => (
              <Field key={side} label={t.crop.side[side]}>
                {(ids) => <Stepper id={ids.id} label={t.crop.side[side]} value={Math.round(sides[side] * 100)} min={0} max={MAX_CROP * 100} onChange={(value) => setSides({ ...sides, [side]: value / 100 })} />}
              </Field>
            ))}
          </fieldset>
          {document.pages > 1 ? (
            <RadioList<CropPages>
              label={t.crop.pages}
              value={where}
              choices={[
                { value: "all", label: t.crop.all },
                { value: "current", label: t.crop.current(page) },
                { value: "some", label: t.crop.some },
              ]}
              onChange={setWhere}
            />
          ) : null}
          {where === "some" ? (
            <Field label={t.crop.pagesLabel} error={wrong}>
              {(ids) => <input {...ids} className="input" value={text} onChange={(event) => setText(event.target.value)} />}
            </Field>
          ) : null}
          <p className="field-hint">{t.crop.hidden}</p>
        </div>
        <AreaEditor
          document={document}
          page={page}
          onPage={setPage}
          areas={[{ page, ...frame }]}
          selected={selected}
          onSelect={setSelected}
          onChange={(_, area) => setSides(sidesFromBox(area))}
          rules={{ min: 0.1, reach: MAX_CROP }}
          label={() => t.crop.area}
          areaClass="area-crop"
          backdrop={<span className="crop-dim" style={{ clipPath: outside(frame) }} />}
        />
      </div>
      <RunBar
        label={t.pdf.action.crop}
        problem={isCropped(sides) ? wrong : t.crop.need}
        onRun={() => onRun({ kind: "crop", ...sides, pages: where === "all" ? null : where === "current" ? String(page) : parsed.ok ? formatPages(parsed.pages) : null })}
      />
    </>
  );
}

/** Everything but the frame. */
function outside({ x, y, width, height }: Box): string {
  const [left, top, right, bottom] = [x, y, x + width, y + height].map((value) => `${value * 100}%`);
  return `polygon(evenodd, 0 0, 100% 0, 100% 100%, 0 100%, 0 0, ${left} ${top}, ${right} ${top}, ${right} ${bottom}, ${left} ${bottom}, ${left} ${top})`;
}
