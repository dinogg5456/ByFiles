import type { OfficeTool } from "../lib/api";

export const officeEs = {
  tools: "Herramientas de Word y Excel",
  groups: { teach: "Con un ejemplo", sheets: "Excel", files: "Muchos archivos" },
  names: {
    extract: "Documentos a Excel", fill: "Excel a documentos",
    merge: "Unir hojas", split: "Dividir hojas", compare: "Comparar",
    replace: "Buscar y reemplazar", rename: "Renombrar",
  },
  intro: {
    extract: "Marca los datos en un documento y ByFiles los busca en todos los que se le parecen.",
    fill: "Un documento de Word y una lista de Excel: sale un documento por cada fila.",
    merge: "Junta varios archivos en una sola tabla o en un solo libro.",
    split: "Separa un archivo por hojas, por número de filas o por los valores de una columna.",
    compare: "Mira qué cambió entre dos versiones de un archivo.",
    replace: "Cambia un texto en muchos Word, Excel y PowerPoint a la vez, sin perder el formato.",
    rename: "ByFiles lee cada documento y propone un nombre con su fecha, tipo y emisor.",
  },
  results: "Resultados",
  /** Job kinds, for the history. */
  jobs: {
    mergeSheets: "Unir hojas", splitSheet: "Dividir hojas", compareSheets: "Comparar", replaceText: "Buscar y reemplazar", fillTemplate: "Excel a documentos",
  } as Record<OfficeTool["kind"], string>,
};
export const officeEn: typeof officeEs = {
  tools: "Word and Excel tools",
  groups: { teach: "From an example", sheets: "Excel", files: "Many files" },
  names: {
    extract: "Documents to Excel", fill: "Excel to documents",
    merge: "Join sheets", split: "Split sheets", compare: "Compare",
    replace: "Find and replace", rename: "Rename",
  },
  intro: {
    extract: "Mark the data in one document and ByFiles finds it in all the ones that look like it.",
    fill: "A Word document and an Excel list: you get one document per row.",
    merge: "Bring several files together in one table or one workbook.",
    split: "Separate a file by sheets, by number of rows or by the values of a column.",
    compare: "See what changed between two versions of a file.",
    replace: "Change a text in many Word, Excel and PowerPoint files at once, keeping their format.",
    rename: "ByFiles reads each document and suggests a name with its date, type and issuer.",
  },
  results: "Results",
  jobs: { mergeSheets: "Join sheets", splitSheet: "Split sheets", compareSheets: "Compare", replaceText: "Find and replace", fillTemplate: "Excel to documents" },
};
