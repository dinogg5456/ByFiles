import type { PdfInfo, PdfTool, PdfToolRequest } from "./api";

/** Merging takes one password per file; the other tools have a single input. */
export function pdfRequest(inputs: string[], tool: PdfTool, passwordFor: (path: string) => string | undefined): PdfToolRequest {
  if (tool.kind !== "merge") return { inputs, tool, password: passwordFor(inputs[0]) ?? null };
  const passwords = inputs.map((path) => passwordFor(path) ?? null);
  return passwords.some((password) => password !== null) ? { inputs, tool, passwords } : { inputs, tool };
}

export const META_FIELDS = ["title", "author", "subject", "keywords"] as const;
export type MetaValues = Record<(typeof META_FIELDS)[number], string>;

export function metaValues(info: PdfInfo): MetaValues {
  return { title: info.title ?? "", author: info.author ?? "", subject: info.subject ?? "", keywords: info.keywords ?? "" };
}

/** Sends only what changed; null when there is nothing to do. */
export function metadataTool(before: MetaValues, after: MetaValues, clear: boolean): PdfTool | null {
  const change = (field: (typeof META_FIELDS)[number]) => {
    const value = after[field].trim();
    if (clear) return value || null;
    return value === before[field].trim() ? null : value;
  };
  const [title, author, subject, keywords] = META_FIELDS.map(change);
  if (!clear && [title, author, subject, keywords].every((value) => value === null)) return null;
  return { kind: "metadata", title, author, subject, keywords, clear };
}
