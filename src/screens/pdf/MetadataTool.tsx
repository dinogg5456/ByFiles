import { useEffect, useState } from "react";
import { Field, Toggle } from "../../components/controls";
import { ErrorText } from "../../components/ErrorText";
import { useT } from "../../i18n";
import type { ApiError, PdfInfo } from "../../lib/api";
import { backend, toApiError } from "../../lib/backend";
import { META_FIELDS, metadataTool, metaValues, type MetaValues } from "../../lib/pdfRequest";
import { passwordFor } from "../../state/previews";
import type { PageToolProps } from "./PageTools";
import { RunBar } from "./RunBar";

export function MetadataTool({ document, onRun }: PageToolProps) {
  const t = useT();
  const [info, setInfo] = useState<PdfInfo | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  useEffect(() => {
    let live = true;
    backend.pdfInfo(document.path, passwordFor(document.path)).then(
      (value) => live && setInfo(value),
      (reason) => live && setError(toApiError(reason)),
    );
    return () => {
      live = false;
    };
  }, [document.path]);
  if (error)
    return (
      <div className="pad">
        <ErrorText error={error} />
      </div>
    );
  if (!info)
    return (
      <p className="muted pad" role="status">
        {t.common.loading}
      </p>
    );
  return <MetadataForm info={info} onRun={onRun} />;
}

function MetadataForm({ info, onRun }: { info: PdfInfo; onRun: PageToolProps["onRun"] }) {
  const t = useT();
  const before = metaValues(info);
  const [values, setValues] = useState<MetaValues>(before);
  const [clear, setClear] = useState(false);
  const tool = metadataTool(before, values, clear);
  return (
    <>
      <div className="tool-scroll">
        <div className="meta-form">
          {META_FIELDS.map((field) => (
            <Field key={field} label={t.metadata.fields[field]} hint={field === "keywords" ? t.metadata.keywordsHint : undefined}>
              {(ids) => <input {...ids} className="input" value={values[field]} maxLength={500} onChange={(event) => setValues({ ...values, [field]: event.target.value })} />}
            </Field>
          ))}
          <div className="toggle-row">
            <span>
              {t.metadata.clear}
              <small>{t.metadata.clearHint}</small>
            </span>
            <Toggle
              label={t.metadata.clear}
              checked={clear}
              onChange={(on) => {
                setClear(on);
                setValues(on ? { title: "", author: "", subject: "", keywords: "" } : before);
              }}
            />
          </div>
          <p className="muted">
            {t.pdf.pageCount(info.pages)}
            {info.creator && !clear ? `. ${t.metadata.creator(info.creator)}` : ""}
          </p>
        </div>
      </div>
      <RunBar
        label={t.pdf.action.metadata}
        problem={tool ? null : t.metadata.unchanged}
        onRun={() => {
          if (tool) onRun(tool);
        }}
      />
    </>
  );
}
