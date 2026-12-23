import { useState, type ReactNode } from "react";
import { useT, type Dict } from "../i18n";
import type { ConvertOptions } from "../lib/api";
import { languageName } from "../lib/display";
import type { OptionKey } from "../lib/options";
import { parsePages, type PagesResult } from "../lib/pages";
import { formatTime, parseTime } from "../lib/time";
import { ocrLanguages } from "../state/resources";
import { Button, Field, Segmented, Toggle } from "./controls";

interface PanelProps { keys: readonly OptionKey[]; options: ConvertOptions; onChange: (options: ConvertOptions) => void }

export function pagesProblem(result: PagesResult, t: Dict, total?: number): string | null {
  if (result.ok) return null;
  return result.reason === "outOfRange" ? t.pages.outOfRange(result.token, total) : t.pages[result.reason](result.token);
}

export function OptionsPanel({ keys, options, onChange }: PanelProps) {
  const t = useT();
  if (keys.length === 0) return <p className="muted">{t.options.none}</p>;
  const set = (change: Partial<ConvertOptions>) => onChange({ ...options, ...change });
  const controls: Record<OptionKey, () => ReactNode> = {
    quality: () => <Quality value={options.quality ?? null} onChange={(quality) => set({ quality })} />,
    dpi: () => (
      <NumberSelect
        label={t.options.dpi}
        value={options.dpi ?? null}
        automatic={t.options.auto}
        values={[96, 150, 300, 600]}
        text={(dpi) => `${t.options.dpiValue(dpi)}, ${t.options.dpiHints[dpi]}`}
        onChange={(dpi) => set({ dpi })}
      />
    ),
    maxSize: () => (
      <fieldset className="field">
        <legend>{t.options.maxSize}</legend>
        <div className="pair">
          <PixelInput label={t.options.width} value={options.maxWidth ?? null} onChange={(maxWidth) => set({ maxWidth })} />
          <span aria-hidden>×</span>
          <PixelInput label={t.options.height} value={options.maxHeight ?? null} onChange={(maxHeight) => set({ maxHeight })} />
        </div>
        <p className="field-hint">{t.options.maxSizeHint}</p>
      </fieldset>
    ),
    stripMetadata: () => (
      <div className="toggle-row">
        <span>
          {t.options.stripMetadata}
          <small>{t.options.stripMetadataHint}</small>
        </span>
        <Toggle label={t.options.stripMetadata} checked={options.stripMetadata ?? false} onChange={(stripMetadata) => set({ stripMetadata })} />
      </div>
    ),
    pages: () => (
      <Field label={t.options.pages} error={options.pages ? pagesProblem(parsePages(options.pages), t) : null}>
        {(ids) => <input {...ids} className="input" value={options.pages ?? ""} placeholder={t.options.pagesPlaceholder} onChange={(event) => set({ pages: event.target.value.trim() ? event.target.value : null })} />}
      </Field>
    ),
    ocr: () => (
      <>
        <Field label={t.options.ocr}>
          {(ids) => (
            <select {...ids} className="input" value={options.ocr ?? "auto"} onChange={(event) => set({ ocr: event.target.value as ConvertOptions["ocr"] })}>
              <option value="auto">{t.options.ocrAuto}</option>
              <option value="always">{t.options.ocrAlways}</option>
              <option value="never">{t.options.ocrNever}</option>
            </select>
          )}
        </Field>
        {options.ocr === "never" ? null : <OcrLanguageSelect value={options.ocrLanguage ?? null} onChange={(ocrLanguage) => set({ ocrLanguage })} />}
      </>
    ),
    audioBitrate: () => (
      <NumberSelect label={t.options.audioBitrate} value={options.audioBitrateKbps ?? null} automatic={t.options.auto} values={[96, 128, 192, 256, 320]} text={(rate) => `${rate} kbps`} onChange={(audioBitrateKbps) => set({ audioBitrateKbps })} />
    ),
    videoHeight: () => (
      <NumberSelect label={t.options.videoHeight} value={options.videoHeight ?? null} automatic={t.options.same} values={[2160, 1440, 1080, 720, 480, 360]} text={(height) => (height === 2160 ? "4K (2160p)" : `${height}p`)} onChange={(videoHeight) => set({ videoHeight })} />
    ),
    fps: () => <NumberSelect label={t.options.fps} value={options.fps ?? null} automatic={t.options.same} values={[60, 30, 25, 24, 15, 10]} text={String} onChange={(fps) => set({ fps })} />,
    trim: () => (
      <fieldset className="field">
        <legend>{t.options.trim}</legend>
        <div className="pair">
          <TimeInput label={t.options.trimStart} placeholder={t.options.trimStartPlaceholder} value={options.trimStart ?? null} onChange={(trimStart) => set({ trimStart })} />
          <span aria-hidden>–</span>
          <TimeInput label={t.options.trimEnd} placeholder={t.options.trimEndPlaceholder} value={options.trimEnd ?? null} onChange={(trimEnd) => set({ trimEnd })} />
        </div>
        {options.trimEnd != null && options.trimEnd <= (options.trimStart ?? 0) ? <p className="field-error">{t.options.problem.trim}</p> : <p className="field-hint">{t.options.trimHint}</p>}
      </fieldset>
    ),
    csvDelimiter: () => (
      <Field label={t.options.csvDelimiter}>
        {(ids) => (
          <select {...ids} className="input" value={options.csvDelimiter ?? ""} onChange={(event) => set({ csvDelimiter: event.target.value || null })}>
            <option value="">{t.options.csvAuto}</option>
            <option value=",">{t.options.csvComma}</option>
            <option value=";">{t.options.csvSemicolon}</option>
            <option value={"\t"}>{t.options.csvTab}</option>
          </select>
        )}
      </Field>
    ),
  };
  const touched = Object.values(options).some((value) => value !== null && value !== undefined && value !== false && value !== "auto");
  return (
    <div className="options">
      {keys.map((key) => (
        <div key={key} className="option">
          {controls[key]()}
        </div>
      ))}
      {touched ? (
        <Button kind="quiet" onClick={() => onChange({})}>
          {t.options.reset}
        </Button>
      ) : null}
    </div>
  );
}

function Quality({ value, onChange }: { value: number | null; onChange: (value: number | null) => void }) {
  const t = useT();
  return (
    <Field label={t.options.quality}>
      {(ids) => (
        <>
          <Segmented
            label={t.options.quality}
            value={value === null ? "auto" : "manual"}
            choices={[
              { value: "auto", label: t.options.qualityAuto },
              { value: "manual", label: value === null ? "1–100" : String(value) },
            ]}
            onChange={(mode) => onChange(mode === "auto" ? null : 80)}
          />
          {value === null ? null : (
            <div className="range">
              <input {...ids} type="range" min={10} max={100} value={value} style={{ "--fill": `${((value - 10) / 90) * 100}%` } as React.CSSProperties} onChange={(event) => onChange(event.target.valueAsNumber)} />
              <span>{t.options.qualityLow}</span>
              <span>{t.options.qualityHigh}</span>
            </div>
          )}
        </>
      )}
    </Field>
  );
}

interface NumberSelectProps { label: string; value: number | null; automatic: string; values: number[]; text: (value: number) => string; onChange: (value: number | null) => void }
function NumberSelect({ label, value, automatic, values, text, onChange }: NumberSelectProps) {
  return (
    <Field label={label}>
      {(ids) => (
        <select {...ids} className="input" value={value ?? ""} onChange={(event) => onChange(event.target.value ? Number(event.target.value) : null)}>
          <option value="">{automatic}</option>
          {values.map((item) => (
            <option key={item} value={item}>
              {text(item)}
            </option>
          ))}
        </select>
      )}
    </Field>
  );
}

function PixelInput({ label, value, onChange }: { label: string; value: number | null; onChange: (value: number | null) => void }) {
  return (
    <input
      className="input"
      inputMode="numeric"
      aria-label={label}
      placeholder={label}
      value={value ?? ""}
      onChange={(event) => {
        const next = Number(event.target.value.replace(/\D/g, "").slice(0, 5));
        onChange(next > 0 ? next : null);
      }}
    />
  );
}

function TimeInput({ label, placeholder, value, onChange }: { label: string; placeholder: string; value: number | null; onChange: (value: number | null) => void }) {
  const t = useT();
  // Keeps what was typed until it is left, so "1:3" is not rewritten halfway through "1:30".
  const [draft, setDraft] = useState<string | null>(null);
  const invalid = draft !== null && parseTime(draft) === undefined;
  return (
    <input
      className="input"
      aria-label={label}
      aria-invalid={invalid}
      title={invalid ? t.options.invalidTime : undefined}
      placeholder={placeholder}
      value={draft ?? (value === null ? "" : formatTime(value))}
      onChange={(event) => {
        setDraft(event.target.value);
        const seconds = parseTime(event.target.value);
        if (seconds !== undefined) onChange(seconds);
      }}
      onBlur={() => setDraft(null)}
    />
  );
}

export function OcrLanguageSelect({ value, onChange }: { value: string | null; onChange: (value: string | null) => void }) {
  const t = useT();
  const languages = ocrLanguages.use();
  return (
    <Field label={t.options.ocrLanguage} hint={languages?.length === 0 ? t.ocr.noLanguages : undefined}>
      {(ids) => (
        <select {...ids} className="input" value={value ?? ""} onChange={(event) => onChange(event.target.value || null)}>
          <option value="">{t.options.ocrLanguageAuto}</option>
          {languages?.map((tag) => (
            <option key={tag} value={tag}>
              {languageName(tag, t)}
            </option>
          ))}
        </select>
      )}
    </Field>
  );
}
