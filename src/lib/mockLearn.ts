// Simulated answers for extracting data, filling documents and renaming. Browser only.
import type { ApiError, DocumentKind, ErrorCode, ExtractedValue, ExtractTemplate, FieldKind, NameFacts } from "./api";
import type { Backend } from "./backend";
import { fold } from "./learn";
import { fileName } from "./paths";

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const reject = (code: ErrorCode, detail: string) => Promise.reject<never>({ code, detail } satisfies ApiError);
function hash(text: string): number {
  let h = 7;
  for (const char of text) h = (h * 31 + char.charCodeAt(0)) >>> 0;
  return h;
}
async function open(path: string, password?: string) {
  if (path.includes("(protegido)") && password !== "1234") return reject("password", "password required or incorrect");
  if (path.includes("dañado")) return reject("invalidInput", "xref table not found");
}

const ISSUERS = ["Energía del Norte S.A.S.", "Aguas de la Sabana", "Papelería El Cóndor", "Transportes Muñoz e Hijos Ltda.", "Café Quindío S.A."];
const CLIENTS = ["María Fernanda Ríos", "Juan Sebastián Pérez", "Constructora Andina Ltda.", "Lucía Ñáñez Ortega", "Hotel Casa Blanca", "Andrés Felipe Gutiérrez Santamaría"];
const pad = (value: number) => String(value).padStart(2, "0");

function invoice(path: string) {
  const h = hash(path);
  const [day, month] = [1 + (h % 28), 1 + ((h >>> 5) % 11)];
  const total = 48_000 + (h % 2_900_000) / 100;
  const tax = Math.round(total * 19) / 100;
  const money = (value: number) => `$ ${value.toLocaleString("es", { minimumFractionDigits: 2, useGrouping: "always" } as Intl.NumberFormatOptions)}`;
  return {
    issuer: ISSUERS[h % ISSUERS.length],
    number: { text: `FV-${2000 + (h % 7999)}`, value: `FV-${2000 + (h % 7999)}` },
    date: { text: `${pad(day)}/${pad(month)}/2026`, value: `2026-${pad(month)}-${pad(day)}` },
    client: { text: CLIENTS[(h >>> 3) % CLIENTS.length], value: CLIENTS[(h >>> 3) % CLIENTS.length] },
    tax: { text: money(tax), value: tax.toFixed(2) },
    total: { text: money(total), value: total.toFixed(2) },
  };
}
type Known = Exclude<keyof ReturnType<typeof invoice>, "issuer">;
/** What there is at each height of the page. */
const ON_PAGE: [until: number, field: Known, name: string, label: string, kind: FieldKind][] = [
  [0.16, "number", "Factura N.º", "Factura N.º", "text"],
  [0.27, "date", "Fecha", "Fecha:", "date"],
  [0.42, "client", "Cliente", "Señor(a):", "text"],
  [0.6, "tax", "IVA", "IVA 19 %", "number"],
  [0.86, "total", "Total", "Total a pagar", "number"],
];

let templates: ExtractTemplate[] = [
  {
    id: "t1",
    name: "Facturas de la luz",
    fields: [
      { name: "Factura N.º", kind: "text", area: { page: 1, x: 0.62, y: 0.1, width: 0.24, height: 0.024 }, anchor: { text: "Factura N.º", dx: 0.14, dy: 0 } },
      { name: "Fecha", kind: "date", area: { page: 1, x: 0.62, y: 0.2, width: 0.2, height: 0.024 }, anchor: { text: "Fecha:", dx: 0.1, dy: 0 } },
      { name: "Cliente", kind: "text", area: { page: 1, x: 0.12, y: 0.34, width: 0.44, height: 0.024 }, anchor: { text: "Señor(a):", dx: 0, dy: 0.02 } },
      { name: "Total", kind: "number", area: { page: 1, x: 0.62, y: 0.71, width: 0.26, height: 0.028 }, anchor: { text: "Total a pagar", dx: 0.2, dy: 0 } },
    ],
  },
];

const FACT_KINDS: DocumentKind[] = ["invoice", "receipt", "contract", "quote", "payslip", "statement", "letter", "certificate", "report"];

export const mockLearn: Pick<Backend, "templateText" | "viewable" | "learnField" | "extractFields" | "saveTable" | "extractTemplates" | "saveExtractTemplate" | "deleteExtractTemplate" | "nameFacts" | "renameFiles"> = {
  async templateText(path) {
    await wait(350);
    await open(path);
    return [
      "CONTRATO DE PRESTACIÓN DE SERVICIOS",
      "",
      "Entre los suscritos, de una parte Constructora Andina Ltda., con NIT 900.412.778-3, representada legalmente por Marta Lucía Quintero, que en adelante se llamará «EL CONTRATANTE», y de otra parte {{Cliente}}, con NIT {{nit}}, que en adelante se llamará «EL CONTRATISTA», se celebra este contrato.",
      "PRIMERA. Objeto. EL CONTRATISTA se obliga a prestar sus servicios en la ciudad de Medellín, con la dedicación y el cuidado que exige la labor.",
      "SEGUNDA. Valor. El valor del contrato es de {{Valor}} pesos, que se pagarán en un solo contado dentro de los treinta días siguientes a la entrega.",
      "TERCERA. Plazo. El contrato empieza el {{Fecha}} y termina cuando las partes reciban a satisfacción lo acordado.",
      "CUARTA. Confidencialidad. Ana Torres, de la oficina jurídica, guardará copia de este documento. {{Cliente}} mantendrá reserva sobre la información de Anapoima y sus alrededores que conozca por este contrato.",
      "",
      "Para constancia se firma en dos ejemplares del mismo tenor.",
      "{{Cliente}}",
      "NIT {{nit}}",
      "{{Firma testigo}}",
    ];
  },
  async viewable(path) {
    if (/\.(pdf|jpe?g|png|webp|avif|heic|tiff?|bmp|gif)$/i.test(path)) return path;
    await wait(900);
    return `${path}.pdf`;
  },
  async learnField(path, area, password) {
    await wait(260 + (hash(JSON.stringify(area)) % 500));
    await open(path, password);
    const middle = area.y + area.height / 2;
    const found = ON_PAGE.find(([until]) => middle < until);
    if (!found) return { text: "", kind: "text", anchor: null, name: null };
    const [, field, name, text, kind] = found;
    return { text: invoice(path)[field].text, kind, anchor: { text, dx: 0.12, dy: 0 }, name };
  },
  async extractFields(path, fields, password) {
    await wait(500 + (hash(path) % 1500));
    await open(path, password);
    const data = invoice(path);
    const down = ((hash(path) % 7) - 3) / 100;
    return fields.map((field): ExtractedValue => {
      const name = fold(field.name);
      const known = ON_PAGE.find(([, , label]) => fold(label) === name) ?? ON_PAGE.find(([until]) => field.area.y + field.area.height / 2 < until);
      const luck = hash(path + (known?.[1] ?? name)) % 100;
      if (!known || /IMG_|firma/.test(path) || luck < 6) return { text: "", value: "", certainty: "missing", area: null };
      const area = { ...field.area, y: Math.max(0, field.area.y + down) };
      const { text, value } = data[known[1]];
      // What a tired scanner does: 0 as O, 1 as l.
      if (luck < 18) return { text: text.replace("0", "O").replace("1", "l"), value: field.kind === "text" ? text.replace("0", "O").replace("1", "l") : value, certainty: "doubt", area };
      return { text, value: field.kind === "text" ? text : value, certainty: "sure", area };
    });
  },
  async saveTable(name, columns, rows, outputDir) {
    console.info("save table", { name, columns, rows, outputDir });
    await wait(700);
    return [`${outputDir}\\${name}.xlsx`];
  },
  async extractTemplates() {
    await wait(120);
    return templates;
  },
  async saveExtractTemplate(template) {
    await wait(120);
    templates = templates.some((item) => item.id === template.id) ? templates.map((item) => (item.id === template.id ? template : item)) : [...templates, template];
  },
  async deleteExtractTemplate(id) {
    templates = templates.filter((item) => item.id !== id);
  },
  async nameFacts(path, password): Promise<NameFacts> {
    const name = fileName(path);
    const h = hash(name);
    await wait(300 + (h % 1100));
    await open(path, password);
    const none: NameFacts = { date: null, kind: null, issuer: null, number: null, total: null, title: null };
    if (/IMG_|firma/.test(name)) return none;
    const { date, number, total, issuer } = invoice(name);
    const kind = /contrat/i.test(name) ? "contract" : /informe|tesis/i.test(name) ? "report" : /propuesta|presupuesto/i.test(name) ? "quote" : /factura/i.test(name) ? "invoice" : FACT_KINDS[h % FACT_KINDS.length];
    if (kind === "report") return { ...none, kind, date: date.value, title: name.replace(/\.[^.]+$/, "") };
    // Two documents with the same data, a slash in a number and a few gaps.
    if (/copia/i.test(name)) return { date: "2026-03-14", kind: "invoice", issuer: "Energía del Norte S.A.S.", number: "FV-2291", total: "184500.00", title: "Factura electrónica de venta" };
    return { date: h % 5 ? date.value : null, kind, issuer, number: h % 4 ? number.value.replace("-", h % 3 ? "-" : "/") : null, total: kind === "letter" || kind === "certificate" ? null : total.value, title: null };
  },
  async renameFiles(items) {
    await wait(400);
    return items.map(({ path, name }) =>
      name.includes("falla") ? { from: path, to: null, error: { code: "io", detail: "the file is open in another program" } } : { from: path, to: path.slice(0, path.length - fileName(path).length) + name + (/\.[^.\\]+$/.exec(path)?.[0] ?? ""), error: null },
    );
  },
};
