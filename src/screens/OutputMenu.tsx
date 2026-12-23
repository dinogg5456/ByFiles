import { Menu, MenuItem } from "../components/Menu";
import { useT } from "../i18n";
import { platform } from "../lib/backend";
import { useStore } from "../lib/store";
import { outputDirStore } from "../state/convert";
import { settingsStore } from "../state/settings";
import { notifyError } from "../state/ui";

/** Where results go, for this session. The permanent choice is in Ajustes. */
export function OutputMenu() {
  const t = useT();
  const fallback = useStore(settingsStore, (settings) => settings.outputDir);
  const override = useStore(outputDirStore);
  const folder = override === undefined ? fallback : override;
  async function choose() {
    try {
      const picked = await platform.pickFolder(t.convert.outputTo);
      if (picked) outputDirStore.set(picked);
    } catch (error) {
      notifyError(error);
    }
  }
  return (
    <div className="output">
      <span>{t.convert.outputTo}</span>
      <Menu up label={folder ? <bdi title={folder}>{folder}</bdi> : t.convert.besideOriginal} ariaLabel={`${t.convert.outputTo}: ${folder ?? t.convert.besideOriginal}`}>
        <MenuItem onClick={() => outputDirStore.set(null)}>{t.convert.besideOriginal}</MenuItem>
        {fallback ? <MenuItem onClick={() => outputDirStore.set(undefined)}>{fallback}</MenuItem> : null}
        <MenuItem onClick={() => void choose()}>{t.convert.otherFolder}</MenuItem>
      </Menu>
    </div>
  );
}
