export function fileName(path: string): string {
  return path.slice(Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/")) + 1) || path;
}

export function parentFolder(path: string): string {
  const cut = Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/"));
  return cut > 0 ? path.slice(0, cut) : path;
}

/** Splits a name so the start can be shortened while the end, with its extension, stays visible. */
export function splitName(name: string): [string, string] {
  const dot = name.lastIndexOf(".");
  const tail = dot > 0 && name.length - dot <= 8 ? name.length - dot + 3 : 6;
  return name.length > tail + 6 ? [name.slice(0, -tail), name.slice(-tail)] : [name, ""];
}
