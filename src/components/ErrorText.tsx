import { useT } from "../i18n";
import type { ApiError } from "../lib/api";

export function ErrorText({ error }: { error: ApiError }) {
  const t = useT();
  return (
    <div className="error-text">
      <p>
        <strong>{t.errors.title[error.code]}.</strong> {t.errors.hint[error.code]}
      </p>
      {error.detail ? (
        <details>
          <summary>{t.common.details}</summary>
          <code>{error.detail}</code>
        </details>
      ) : null}
    </div>
  );
}
