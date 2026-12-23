import original from "../assets/bylabs-mark.svg?raw";
import { LOWER_BLADE, MARK_BOX, UPPER_BLADE } from "../lib/mark";
import { describe, expect, it } from "vitest";
import type { Catalog, FileInfo, Job } from "../lib/api";
import { contrast, formatLook, indexCatalog } from "../lib/formats";
import { optionProblem, optionsFor, relevantOptions } from "../lib/options";
import { addFiles, EMPTY_QUEUE, groupEntries, isPending, measure, removeEntries } from "../state/files";

const format = (id: string, family: Catalog["formats"][number]["family"]) => ({ id, label: id.toUpperCase(), family, extensions: [id] });
const catalog = indexCatalog({
  formats: [format("pdf", "document"), format("docx", "document"), format("txt", "document"), format("jpg", "image"), format("png", "image"), format("mp3", "audio"), format("csv", "sheet")],
  routes: [
    { from: "pdf", to: "txt", fidelity: "basic" },
    { from: "pdf", to: "docx", fidelity: "basic" },
    { from: "pdf", to: "docx", fidelity: "good" },
    { from: "pdf", to: "jpg", fidelity: "high" },
    { from: "jpg", to: "png", fidelity: "high" },
    { from: "jpg", to: "unknown", fidelity: "high" },
  ],
});
const file = (name: string, type: string | null): FileInfo => ({ path: `C:\\${name}`, name, size: 10, format: type });
const job = (id: number, state: Job["state"], progress = 0): Job => ({
  id, name: "", inputs: [], from: "pdf", to: "docx", tool: null, state, progress, stage: "", outputs: [], errorCode: null, errorDetail: null, watchId: null,
});

describe("catalogue", () => {
  it("puts common targets first and keeps the best of repeated routes", () => {
    expect(catalog.routesFrom("pdf").map((route) => route.to)).toEqual(["docx", "jpg", "txt"]);
    expect(catalog.route("pdf", "docx")?.fidelity).toBe("good");
  });
  it("ignores routes to formats it does not know", () => {
    expect(catalog.routesFrom("jpg").map((route) => route.to)).toEqual(["png"]);
  });
  it("gives every format readable text and a colour that shows on black", () => {
    const ids = "pdf docx doc odt rtf txt html md epub xlsx xls ods csv json xml yaml pptx ppt odp jpg png webp avif heic tiff bmp gif ico svg mp3 wav flac aac ogg mp4 mkv mov webm avi zip 7z tar targz rar folder other";
    for (const id of ids.split(" ")) {
      const look = formatLook(id);
      expect(contrast(look.color, look.ink), id).toBeGreaterThanOrEqual(4.5);
      // Dark theme: the sheet itself must show on the black ground.
      expect(contrast(look.color, "#131313"), id).toBeGreaterThanOrEqual(2.2);
    }
  });
});

describe("queue", () => {
  const files = [file("a.pdf", "pdf"), file("b.jpg", "jpg"), file("c.pdf", "pdf"), file("x.dwg", null), file("m.mp3", "mp3")];
  const queue = addFiles(EMPTY_QUEUE, files, catalog);

  it("groups by format with a default target each", () => {
    expect(groupEntries(queue.entries).map((group) => [group.format, group.entries.length, group.bytes])).toEqual([["pdf", 2, 20], ["jpg", 1, 10]]);
    expect(queue.plans).toMatchObject({ pdf: { to: "docx" }, jpg: { to: "png" } });
    expect(queue.selected).toBe("pdf");
  });
  it("sets aside unknown files and those without routes", () => {
    expect(queue.rejected.map((item) => item.name)).toEqual(["x.dwg", "m.mp3"]);
  });
  it("does not add a file twice nor touch a chosen target", () => {
    const chosen = { ...queue, plans: { ...queue.plans, pdf: { to: "txt", options: {} } } };
    const again = addFiles(chosen, [files[0], file("d.pdf", "pdf"), file("d.pdf", "pdf")], catalog);
    expect(again.entries).toHaveLength(4);
    expect(again.plans.pdf.to).toBe("txt");
  });
  it("honours a wanted conversion only if it exists", () => {
    expect(addFiles(EMPTY_QUEUE, files, catalog, { from: "pdf", to: "jpg" }).plans.pdf.to).toBe("jpg");
    expect(addFiles(EMPTY_QUEUE, files, catalog, { from: "pdf", to: "png" }).plans.pdf.to).toBe("docx");
  });
  it("moves the selection when its group disappears", () => {
    const left = removeEntries(queue, (entry) => entry.format === "pdf");
    expect(left.selected).toBe("jpg");
    expect(removeEntries(left, () => true)).toMatchObject({ entries: [], plans: {}, selected: null });
  });
  it("measures progress over what has started", () => {
    const jobs = new Map([[1, job(1, "done", 1)], [2, job(2, "running", 0.5)], [3, job(3, "cancelled", 0.7)]]);
    const jobOf = (id: number) => jobs.get(id);
    const [a, b, c] = queue.entries;
    const entries = [{ ...a, jobId: 1 }, { ...b, jobId: 2 }, { ...c, jobId: 3 }];
    expect(measure(entries, jobOf)).toMatchObject({ total: 3, done: 1, active: 1, pending: 1, failed: 0, fraction: 0.75 });
    expect(entries.map((entry) => isPending(entry, jobOf))).toEqual([false, false, true]);
  });
});

describe("options", () => {
  it("offers only what the route uses", () => {
    expect(optionsFor("pdf", "jpg", catalog)).toEqual(["quality", "dpi", "pages"]);
    expect(optionsFor("pdf", "docx", catalog)).toEqual(["pages", "ocr"]);
    expect(optionsFor("jpg", "png", catalog)).toEqual(["maxSize", "stripMetadata"]);
  });
  it("drops options of other routes and empty ones", () => {
    expect(relevantOptions({ quality: 80, pages: "1-2", dpi: null }, ["pages", "dpi"])).toEqual({ pages: "1-2" });
  });
  it("finds problems only in relevant options", () => {
    expect(optionProblem({ pages: "3-1" }, ["pages"])).toBe("pages");
    expect(optionProblem({ pages: "3-1" }, ["quality"])).toBeNull();
    expect(optionProblem({ trimStart: 5, trimEnd: 5 }, ["trim"])).toBe("trim");
  });
});

describe("brand", () => {
  it("draws the symbol exactly as the original file", () => {
    expect(original).toContain(` d="${UPPER_BLADE}${LOWER_BLADE}"`);
    expect(original).toContain(`viewBox="${MARK_BOX}"`);
  });
});
