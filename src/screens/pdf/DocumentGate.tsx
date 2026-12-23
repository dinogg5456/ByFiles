import { Lock } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Button } from "../../components/controls";
import { PasswordDialog } from "../../components/Dialog";
import { ErrorText } from "../../components/ErrorText";
import { THUMB_WIDTH } from "../../components/PageThumb";
import { useT } from "../../i18n";
import type { FileInfo } from "../../lib/api";
import { rememberPassword, usePreview } from "../../state/previews";

export interface Document { path: string; pages: number; ratio: number }

/** Opens the PDF, asking for its password if needed, before showing a tool that works on its pages. */
export function DocumentGate({ file, children }: { file: FileInfo; children: (document: Document) => ReactNode }) {
  const t = useT();
  const [asking, setAsking] = useState(false);
  const first = usePreview(file.path, 1, THUMB_WIDTH);
  if (first.state === "ready") {
    const { pages, width, height } = first.preview;
    return children({ path: file.path, pages, ratio: width / height });
  }
  if (first.state === "loading")
    return (
      <p className="muted pad" role="status">
        {t.common.loading}
      </p>
    );
  if (first.error.code !== "password")
    return (
      <div className="pad">
        <ErrorText error={first.error} />
      </div>
    );
  return (
    <div className="dropzone">
      <Lock size={30} aria-hidden />
      <h3>{t.errors.title.password}</h3>
      <Button kind="main" onClick={() => setAsking(true)}>
        {t.jobs.enterPassword}
      </Button>
      {asking ? (
        <PasswordDialog
          name={file.name}
          onClose={() => setAsking(false)}
          onSubmit={(password) => {
            rememberPassword(file.path, password);
            setAsking(false);
          }}
        />
      ) : null}
    </div>
  );
}
