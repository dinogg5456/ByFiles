import { FileOutput, FilePen, GitCompare, Layers, Replace, SquareSplitVertical, TableProperties, type LucideIcon } from "lucide-react";
import { Activity, useState, type ComponentType } from "react";
import { useT } from "../i18n";
import CompareSheets from "./office/CompareSheets";
import ExtractData from "./office/ExtractData";
import FillDocuments from "./office/FillDocuments";
import MergeSheets from "./office/MergeSheets";
import RenameFiles from "./office/RenameFiles";
import ReplaceText from "./office/ReplaceText";
import SplitSheet from "./office/SplitSheet";

const TOOLS = { extract: ExtractData, fill: FillDocuments, merge: MergeSheets, split: SplitSheet, compare: CompareSheets, replace: ReplaceText, rename: RenameFiles } satisfies Record<string, ComponentType>;
type ToolId = keyof typeof TOOLS;
const GROUPS: [group: "teach" | "sheets" | "files", tools: [ToolId, LucideIcon][]][] = [
  ["teach", [["extract", TableProperties], ["fill", FileOutput]]],
  ["sheets", [["merge", Layers], ["split", SquareSplitVertical], ["compare", GitCompare]]],
  ["files", [["replace", Replace], ["rename", FilePen]]],
];

/** Each tool owns its files and its intake. Hidden ones keep their half-finished work. */
export default function OfficeScreen() {
  const t = useT();
  const [tool, setTool] = useState<ToolId>("extract");
  const [visited, setVisited] = useState<ToolId[]>(["extract"]);
  function open(id: ToolId) {
    setTool(id);
    setVisited((current) => (current.includes(id) ? current : [...current, id]));
  }
  return (
    <div className="tools">
      <nav className="tool-rail" aria-label={t.office.tools}>
        {GROUPS.map(([group, tools]) => (
          <section key={group} aria-label={t.office.groups[group]}>
            <h2>{t.office.groups[group]}</h2>
            {tools.map(([id, Icon]) => (
              <button key={id} type="button" aria-current={id === tool ? "page" : undefined} onClick={() => open(id)}>
                <Icon size={17} strokeWidth={1.8} aria-hidden />
                {t.office.names[id]}
              </button>
            ))}
          </section>
        ))}
      </nav>
      {visited.map((id) => {
        const Tool = TOOLS[id];
        return (
          <Activity key={id} mode={id === tool ? "visible" : "hidden"}>
            <section className="tool-work">
              <header className="tool-head">
                <div className="tool-title">
                  <h1>{t.office.names[id]}</h1>
                </div>
                <p>{t.office.intro[id]}</p>
              </header>
              <Tool />
            </section>
          </Activity>
        );
      })}
    </div>
  );
}
