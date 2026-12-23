// Simulated answers for the Excel tools and find and replace. Browser only.
import type { Backend } from "./backend";

export const mockSheets: Pick<Backend, "sheetInfo" | "compareSheets" | "countMatches"> = {
  sheetInfo: async () => [],
  compareSheets: async () => ({ addedRows: 0, removedRows: 0, changedCells: 0, onlyBefore: [], onlyAfter: [], changes: [] }),
  countMatches: async () => ({ count: 0, samples: [] }),
};
