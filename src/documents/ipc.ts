import { invoke } from "@tauri-apps/api/core";
import type { EngineSource, Problem, SelectionUpdate } from "../types";

export type DocumentFormat =
  "doc" | "docx" | "odt" | "rtf" | "markdown" | "html" | "txt" | "pdf";
export type DocumentEngine = "libreoffice" | "pandoc";
export interface Direction {
  source: DocumentFormat;
  target: DocumentFormat;
  engine: DocumentEngine;
}
export interface EngineStatus {
  id: DocumentEngine;
  name: string;
  license: string;
  website: string;
  path: string | null;
  source: EngineSource | null;
  version: string | null;
  problem: Problem | null;
}

export const documentIpc = {
  directions: () => invoke<Direction[]>("document_directions"),
  engines: () => invoke<EngineStatus[]>("document_engines"),
  pick: () => invoke<SelectionUpdate | null>("pick_documents"),
  enginePath: (engine: DocumentEngine) =>
    invoke<EngineStatus | null>("pick_document_engine", { engine }),
  reset: (engine: DocumentEngine) =>
    invoke<EngineStatus>("reset_document_engine", { engine }),
  website: (engine: DocumentEngine) =>
    invoke<void>("open_document_engine_site", { engine }),
  submit: (
    inputs: number[],
    target: DocumentFormat,
    useSavedDirectory: boolean,
  ) =>
    invoke<number>("submit_documents", {
      request: { inputs, target, useSavedDirectory },
    }),
};
