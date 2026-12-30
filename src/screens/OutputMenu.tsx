import { Menu, MenuItem } from "../components/Menu";
import { useT } from "../i18n";
import { platform } from "../lib/backend";
import { useStore } from "../lib/store";
import { outputDirStore } from "../state/convert";
import { settingsStore } from "../state/settings";
import { notifyError } from "../state/ui";

/** Where results go, for this session. The permanent choice is in Ajustes. */
export function OutputMenu({ besideOriginal }: { besideOriginal?: string }) {
  const t = useT();
  const beside = besideOriginal ?? t.convert.besideOriginal;
  const fallback = useStore(settingsStore, (settings) => settings.outputDir);
  const override = useStore(outputDirStore);
  // Without an original to be next to, the folder in the settings always counts.
  const folder = override === undefined || (besideOriginal && override === null) ? fallback : override;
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
      <Menu up label={folder ? <bdi title={folder}>{folder}</bdi> : beside} ariaLabel={`${t.convert.outputTo}: ${folder ?? beside}`}>
        {besideOriginal && fallback ? null : <MenuItem onClick={() => outputDirStore.set(null)}>{beside}</MenuItem>}
        {fallback ? <MenuItem onClick={() => outputDirStore.set(undefined)}>{fallback}</MenuItem> : null}
        <MenuItem onClick={() => void choose()}>{t.convert.otherFolder}</MenuItem>
      </Menu>
    </div>
  );
}
