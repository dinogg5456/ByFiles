import { Button } from "../../components/controls";
import { useT } from "../../i18n";
import { OutputMenu } from "../OutputMenu";

export function RunBar({ label, problem, onRun }: { label: string; /** Why it cannot run yet. */ problem: string | null; onRun: () => void }) {
  const t = useT();
  return (
    <footer className="action-bar">
      <OutputMenu />
      <span className="spacer" />
      <span className="muted run-note">{problem ?? t.pdf.keepsOriginal}</span>
      <Button kind="main" className="btn-big" disabled={problem !== null} onClick={onRun}>
        {label}
      </Button>
    </footer>
  );
}
