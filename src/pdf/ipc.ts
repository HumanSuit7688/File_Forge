import { invoke } from "@tauri-apps/api/core";
import type { SelectionUpdate } from "../types";

export type PageEdit = { page: number; rotation: number };
export type PdfAction =
  | { kind: "merge" | "compress" | "text" }
  | { kind: "organize" | "extract"; pages: PageEdit[] }
  | { kind: "split"; pagesPerFile: number }
  | {
      kind: "raster";
      first: number;
      last: number;
      format: "png" | "jpeg";
      pixels: number;
    }
  | { kind: "create"; paper: "a4" | "letter"; marginMm: number };

export interface PdfAvailability {
  qpdf: boolean;
  pdfium: boolean;
}

export const pdfIpc = {
  availability: () => invoke<PdfAvailability>("pdf_availability"),
  pick: () => invoke<SelectionUpdate | null>("pick_pdfs"),
  metadata: (id: number) => invoke<number>("pdf_metadata", { id }),
  thumbnail: (id: number, page: number) =>
    invoke<string>("pdf_thumbnail", { id, page }),
  run: (inputs: number[], useSavedDirectory: boolean, action: PdfAction) =>
    invoke<number>("submit_pdf", {
      request: { inputs, useSavedDirectory, action },
    }),
};
