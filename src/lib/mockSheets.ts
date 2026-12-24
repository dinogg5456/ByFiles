// Simulated answers for the Excel tools and find and replace. Browser only.
// The name of the file decides: "dañado" cannot be read, "protegido" has a password, "vacío" has no data,
// "Ventas..." disagree in some columns, "Facturas..." have two versions and "igual" makes them equal.
import type { ApiError, Change, CompareOptions, CompareReport, ReplaceRule, SheetInfo } from "./api";
import type { Backend } from "./backend";
import { fileName } from "./paths";

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** Same numbers for the same text, so a reload shows the same data. */
function random(text: string): () => number {
  let seed = 7;
  for (const char of text) seed = (seed * 31 + char.charCodeAt(0)) >>> 0;
  return () => (seed = (seed * 1103515245 + 12345) >>> 0) / 2 ** 32;
}
const pick = <T>(list: readonly T[], next: () => number): T => list[Math.floor(next() * list.length)];

function check(path: string) {
  const name = fileName(path).toLowerCase();
  const error: ApiError | null =
    name.includes("dañado") ? { code: "invalidInput", detail: "invalid Zip archive: Could not find central directory end" }
    : name.includes("protegido") ? { code: "password", detail: "the workbook is encrypted" }
    : null;
  if (error) throw error;
  return name;
}

const CITIES = ["Bogotá", "Medellín", "Cali", "Barranquilla", "Bucaramanga", "Pereira", "Cartagena"];
const CLIENTS = ["Panadería La Espiga", "Ferretería El Tornillo", "Distribuidora Andina S.A.S.", "Clínica San Rafael", "Hotel Mirador del Río", "Transportes Quintero", "Papelería Central", "Constructora Los Cedros Ltda.", "Café Origen", "Farmacia Santa Lucía"];
const SELLERS = ["Laura Méndez", "Andrés Pardo", "Sofía Rincón", "Julián Ortega"];
const PRODUCTS = ["Harina de trigo 25 kg", "Taladro percutor 750 W", "Resma carta 75 g", "Guantes de nitrilo x100", "Cemento gris 50 kg", "Aceite vegetal 20 L"];
const STATES = ["Pagada", "Pendiente", "Vencida"];

type Cell = (row: number, next: () => number) => string;
const money: Cell = (_, next) => (Math.round(next() * 4_800) * 1000 + 45_000).toLocaleString("es-CO");
const day: Cell = (row, next) => `${String(1 + Math.floor(next() * 27)).padStart(2, "0")}/${String(1 + (row % 12)).padStart(2, "0")}/2026`;
const CELLS: Record<string, Cell> = {
  "N.º factura": (row) => `FV-${2041 + row}`,
  Cliente: (_, next) => pick(CLIENTS, next),
  "Nombre del cliente": (_, next) => pick(CLIENTS, next),
  NIT: (_, next) => `900.${100 + Math.floor(next() * 899)}.${100 + Math.floor(next() * 899)}-${Math.floor(next() * 9)}`,
  Ciudad: (_, next) => pick(CITIES, next),
  Vendedor: (_, next) => pick(SELLERS, next),
  Producto: (_, next) => pick(PRODUCTS, next),
  Cantidad: (_, next) => String(1 + Math.floor(next() * 60)),
  Estado: (_, next) => pick(STATES, next),
  Fecha: day,
  Vencimiento: day,
  Observaciones: (_, next) => pick(["", "Entregar en portería", "Requiere orden de compra firmada antes del despacho", ""], next),
};

function sheet(seed: string, name: string, columns: string[], rows: number): SheetInfo {
  const next = random(seed + name);
  return { name, columns, rows, sample: Array.from({ length: Math.min(5, rows) }, (_, row) => columns.map((column) => (CELLS[column] ?? money)(row, next))) };
}

const INVOICE = ["N.º factura", "Fecha", "Cliente", "NIT", "Ciudad", "Valor", "Estado", "Vencimiento", "Observaciones"];

function sheetsOf(path: string): SheetInfo[] {
  const name = check(path);
  const next = random(name);
  const rows = 180 + Math.floor(next() * 2_400);
  if (name.includes("vacío")) return [{ name: "Hoja1", columns: [], rows: 0, sample: [] }];
  if (name.startsWith("ventas")) {
    const columns = ["Fecha", name.includes("marzo") ? "Nombre del cliente" : "Cliente", "Ciudad", "Producto", "Cantidad", "Valor", "Vendedor"];
    if (name.includes("abril")) columns.splice(6, 1);
    if (name.includes("febrero")) columns.push("Descuento");
    return [sheet(name, "Ventas", columns, rows)];
  }
  if (name.startsWith("facturas")) return [sheet(name, "Facturas", INVOICE, 1_284), ...(name.includes("mensual") ? [sheet(name, "Notas crédito", ["N.º nota", "N.º factura", "Fecha", "Valor"], 42)] : [])];
  if (name.startsWith("presupuesto"))
    return [
      sheet(name, "Resumen", ["Capítulo", "Presupuestado", "Ejecutado", "Diferencia"], 14),
      sheet(name, "Materiales", ["Producto", "Proveedor", "Cantidad", "Valor unitario", "Valor", "Ciudad"], 326),
      sheet(name, "Mano de obra", ["Fecha", "Cuadrilla", "Horas", "Valor"], 1_120),
      sheet(name, "Pagos de anticipos y actas parciales", ["N.º factura", "Fecha", "Cliente", "Valor", "Estado"], 58),
    ];
  return [sheet(name, "Hoja1", ["N.º factura", "Cliente", "Ciudad", "Fecha", "Valor", "Estado"], rows)];
}

function edit(column: string, value: string, next: () => number): string {
  if (column === "Estado") return pick(STATES.filter((state) => state !== value), next);
  if (column === "Observaciones") return value ? value.replace("antes del despacho", "y sellada antes del despacho").replace("portería", "bodega 4") : "Cobrar con recargo";
  if (column === "Cliente") return next() > 0.5 ? value.toUpperCase() : `${value} `;
  return (CELLS[column] ?? money)(Math.floor(next() * 30), next);
}

function comparison(before: string, after: string, { ignoreCase, ignoreSpaces }: CompareOptions): CompareReport {
  const [first, second] = [sheetsOf(before), sheetsOf(after)];
  if (/igual/.test(fileName(before) + fileName(after)) || before === after) return { addedRows: 0, removedRows: 0, changedCells: 0, onlyBefore: [], onlyAfter: [], changes: [] };
  const next = random("compare");
  const all: Change[] = [];
  const name = second[0].name;
  for (let row = 2; row < 760; row++) {
    const luck = next();
    const cells = INVOICE.map((column) => CELLS[column]?.(row, next) ?? money(row, next));
    if (luck > 0.965) all.push({ kind: "added", sheet: name, row, column: null, before: "", after: cells.filter(Boolean).join(" | ") });
    else if (luck > 0.94) all.push({ kind: "removed", sheet: name, row, column: null, before: cells.filter(Boolean).join(" | "), after: "" });
    else if (luck > 0.4) {
      const from = 2 + Math.floor(next() * 7);
      for (const at of new Set([from, next() > 0.8 ? 5 : from])) {
        const column = INVOICE[at];
        const [old, now] = [cells[at], edit(column, cells[at], next)];
        const plain = (value: string) => (ignoreCase ? value.toLowerCase() : value).replace(/\s+$/, ignoreSpaces ? "" : "$&");
        if (plain(old) !== plain(now)) all.push({ kind: "changed", sheet: name, row, column, before: old, after: now });
      }
    }
  }
  if (first.length > 1 && second.length > 1)
    all.splice(420, 0, ...[4, 9, 17].map((row): Change => ({ kind: "changed", sheet: second[1].name, row, column: "Valor", before: money(row, next), after: money(row, next) })));
  const count = (kind: Change["kind"]) => all.filter((change) => change.kind === kind).length;
  const names = (from: SheetInfo[], other: SheetInfo[]) => from.filter((item) => !other.some((one) => one.name === item.name)).map((item) => item.name);
  return {
    addedRows: count("added"), removedRows: count("removed"), changedCells: count("changed"),
    onlyBefore: names(first, second), onlyAfter: [...names(second, first), `${name}: Observaciones`],
    changes: all.sort((a, b) => (a.sheet === b.sheet ? a.row - b.row : a.sheet === name ? -1 : 1)).slice(0, 500),
  };
}

const TEXTS = [
  "El presente contrato se celebra entre Distribuidora Andina S.A.S. y el contratista, en la ciudad de Bogotá, el 12 de marzo de 2026.",
  "El valor total del contrato es de $18.500.000, pagaderos en tres cuotas iguales.",
  "Cualquier comunicación se enviará a contacto@andina.com.co con copia a la gerencia.",
  "La vigencia del contrato es de 2026 a 2027 y se renueva si ninguna parte avisa lo contrario.",
  "Distribuidora Andina S.A.S. entregará los productos en la bodega del cliente antes de las 5 p. m.",
  "Resultados del primer trimestre de 2026: las ventas crecieron 14 % frente al año anterior.",
  "Laura Méndez, gerente comercial, presentará la propuesta al cliente el próximo lunes.",
  "Las garantías cubren defectos de fábrica durante doce meses.",
  "Teléfono 601 742 18 90. Calle 45 # 12-30, Bogotá.",
];

function count(path: string, rules: ReplaceRule[]) {
  const name = check(path);
  const next = random(name);
  const texts = Array.from({ length: 3 + Math.floor(next() * 26) }, () => pick(TEXTS.slice(Math.floor(next() * 3)), next));
  const escaped = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const patterns = rules.map((rule) => new RegExp(rule.wholeWord ? `(?<![\\p{L}\\p{N}])${escaped(rule.find)}(?![\\p{L}\\p{N}])` : escaped(rule.find), rule.matchCase ? "gu" : "giu"));
  const found = texts.flatMap((text) =>
    patterns.flatMap((pattern, i) =>
      [...text.matchAll(pattern)].map((match) => ({
        before: `${match.index > 34 ? "…" : ""}${text.slice(Math.max(0, match.index - 34), match.index)}`,
        found: match[0],
        replaced: rules[i].replace,
        after: `${text.slice(match.index + match[0].length, match.index + match[0].length + 40)}${text.length > match.index + match[0].length + 40 ? "…" : ""}`,
      })),
    ),
  );
  return { count: found.length, samples: found.slice(0, 3) };
}

export const mockSheets: Pick<Backend, "sheetInfo" | "compareSheets" | "countMatches"> = {
  async sheetInfo(path) {
    await wait(250 + random(path)() * 900);
    return sheetsOf(path);
  },
  async compareSheets(before, after, options) {
    await wait(1_100);
    return comparison(before, after, options);
  },
  async countMatches(path, rules) {
    await wait(200 + random(path)() * 700);
    return count(path, rules);
  },
};
