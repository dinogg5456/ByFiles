import { useT } from "../i18n";
import { useStore } from "../lib/store";
import { shortcutsStore } from "../state/ui";
import { Dialog } from "./Dialog";

export function ShortcutsDialog() {
  const t = useT();
  const open = useStore(shortcutsStore);
  if (!open) return null;
  const { keys, ...text } = t.shortcuts;
  const groups: [title: string, rows: [keys: string[], action: string][]][] = [
    [text.everywhere, [[[keys.ctrl, "O"], text.open], [[keys.ctrl, "1-6"], text.section], [["F1"], text.help], [["Esc"], text.close]]],
    [text.convert, [[[keys.ctrl, keys.enter], text.start]]],
    [text.page, [[[keys.arrows], text.nudge], [[keys.shift, keys.arrows], text.resize], [[keys.del], text.remove]]],
    [text.sort, [[[keys.space], text.lift], [[keys.arrows], text.move]]],
  ];
  return (
    <Dialog title={text.title} wide onClose={() => shortcutsStore.set(false)}>
      <div className="shortcuts">
        {groups.map(([title, rows]) => (
          <section key={title}>
            <h3>{title}</h3>
            <dl>
              {rows.map(([combo, action]) => (
                <div key={action}>
                  <dt>
                    {combo.map((key) => (
                      <kbd key={key}>{key}</kbd>
                    ))}
                  </dt>
                  <dd>{action}</dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
      </div>
    </Dialog>
  );
}
