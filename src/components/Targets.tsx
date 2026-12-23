import { useId, type CSSProperties } from "react";
import { useT } from "../i18n";
import type { Family, Fidelity } from "../lib/api";
import { formatLabel } from "../lib/display";
import { formatLook } from "../lib/formats";
import { useCatalog } from "../state/app";
import { Dialog } from "./Dialog";
import { FormatBadge } from "./FormatBadge";

const VISIBLE = 6;

interface StripProps { from: string; value: string; onChange: (to: string) => void; onMore: () => void }
/** The usual targets one click away, the rest behind a button. */
export function TargetStrip({ from, value, onChange, onMore }: StripProps) {
  const t = useT();
  const catalog = useCatalog();
  const name = useId();
  const routes = catalog.routesFrom(from);
  const visible = routes.slice(0, VISIBLE).map((route) => route.to);
  if (!visible.includes(value)) visible[visible.length - 1] = value;
  return (
    <div className="targets">
      <div role="radiogroup" aria-label={t.convert.targets} className="target-chips">
        {visible.map((to) => {
          const look = formatLook(to, catalog.formats.get(to)?.family);
          return (
            <label key={to} style={{ "--c": look.color, "--on": look.ink } as CSSProperties}>
              <input type="radio" name={name} checked={to === value} onChange={() => onChange(to)} />
              <span>{formatLabel(to, catalog, t)}</span>
            </label>
          );
        })}
      </div>
      {routes.length > visible.length ? (
        <button type="button" className="more" onClick={onMore}>
          {t.convert.allFormats(routes.length)}
        </button>
      ) : null}
    </div>
  );
}

interface TargetDialogProps { title: string; targets: readonly { to: string; fidelity?: Fidelity }[]; value: string | null; onPick: (to: string) => void; onClose: () => void }
export function TargetDialog({ title, targets, value, onPick, onClose }: TargetDialogProps) {
  const t = useT();
  const catalog = useCatalog();
  const families = Map.groupBy(targets, (route) => catalog.formats.get(route.to)!.family);
  return (
    <Dialog title={title} onClose={onClose} wide>
      {(Object.keys(t.families) as Family[]).map((family) => {
        const routes = families.get(family);
        return routes ? (
          <section key={family} className="target-family">
            <h3>{t.families[family]}</h3>
            <ul>
              {routes.map((route) => (
                <li key={route.to}>
                  <button type="button" aria-pressed={route.to === value} onClick={() => onPick(route.to)}>
                    <FormatBadge format={route.to} />
                    <span>
                      {formatLabel(route.to, catalog, t)}
                      {route.fidelity ? <small>{t.fidelity[route.fidelity]}</small> : null}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </section>
        ) : null;
      })}
    </Dialog>
  );
}
