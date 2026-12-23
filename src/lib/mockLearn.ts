// Simulated answers for extracting data, filling documents and renaming. Browser only.
import type { ExtractTemplate } from "./api";
import type { Backend } from "./backend";

let templates: ExtractTemplate[] = [];

export const mockLearn: Pick<Backend, "templateText" | "viewable" | "learnField" | "extractFields" | "saveTable" | "extractTemplates" | "saveExtractTemplate" | "deleteExtractTemplate" | "nameFacts" | "renameFiles"> = {
  templateText: async () => [],
  viewable: async (path) => path,
  learnField: async () => ({ text: "", kind: "text", anchor: null, name: null }),
  extractFields: async (_, fields) => fields.map(() => ({ text: "", value: "", certainty: "missing", area: null })),
  saveTable: async (name, _, __, outputDir) => [`${outputDir}\\${name}.xlsx`],
  extractTemplates: async () => templates,
  async saveExtractTemplate(template) {
    templates = [...templates.filter((item) => item.id !== template.id), template];
  },
  async deleteExtractTemplate(id) {
    templates = templates.filter((item) => item.id !== id);
  },
  nameFacts: async () => ({ date: null, kind: null, issuer: null, number: null, total: null, title: null }),
  renameFiles: async (items) => items.map(({ path, name }) => ({ from: path, to: path.replace(/[^\\]*(\.[^.\\]+)$/, `${name}$1`), error: null })),
};
