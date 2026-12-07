import type { DocumentFormat } from "./documents/ipc";
import type { MediaAction } from "./media/ipc";
import type { PdfAction } from "./pdf/ipc";

export type Format = "png" | "jpeg" | "webp";
export type Theme = "system" | "light" | "dark";

export interface Operation {
  id: string;
  title: string;
  engineId: string;
  targets: Format[];
}

export type DataFormat = "csv" | "json" | "yaml" | "xls" | "xlsx" | "ods";
export type Delimiter = "comma" | "semicolon" | "tab";

export interface DataDirection {
  id: string;
  title: string;
  engineId: string;
  input: DataFormat;
  output: DataFormat;
}

export type ArchiveFormat = "zip" | "sevenz" | "tar" | "targz";
export type ArchiveAction =
  { kind: "create"; format: ArchiveFormat } | { kind: "extract" };
export type RegisteredOperation =
  Operation | DataDirection | { id: string; title: string; engineId: string };

export interface ArchiveRequest {
  inputs: number[];
  action: ArchiveAction;
  useSavedDirectory: boolean;
}

export interface DataRequest {
  operationId: string;
  input: number;
  delimiter: Delimiter | null;
  sheet?: number | null;
  useSavedDirectory: boolean;
}

export interface SelectedFile {
  id: number;
  name: string;
  path: string;
  category:
    | "image"
    | "pdf"
    | "documents"
    | "media"
    | "data"
    | "archive"
    | "unsupported";
}

export interface SelectionUpdate {
  files: SelectedFile[];
  truncated: boolean;
}

export interface Settings {
  theme: Theme | null;
  directory: string | null;
  parallelism: Parallelism;
  tourDismissed: boolean;
}

export type Parallelism = "sequential" | "balanced";

export type RecipeStep =
  | { kind: "image"; options: ImageOptions }
  | { kind: "pdf"; paper: "a4" | "letter"; marginMm: number }
  | {
      kind: "data";
      operationId: string;
      delimiter: Delimiter | null;
      sheet?: number | null;
    }
  | { kind: "document"; source: DocumentFormat; target: DocumentFormat }
  | { kind: "pdfaction"; action: PdfAction }
  | { kind: "archive"; action: ArchiveAction }
  | {
      kind: "media";
      action: MediaAction;
      startMs: number;
      endMs: number | null;
    };

export interface Recipe {
  version: number;
  steps: RecipeStep[];
}

export interface Preset {
  id: number;
  name: string;
  version: number;
  recipe: Recipe | null;
}

export interface RecipeRequest {
  input: number;
  extraInputs?: number[];
  useSavedDirectory: boolean;
  recipe: Recipe;
}

export interface ImageOptions {
  target: Format;
  quality: number;
  background: [number, number, number];
  conflict: "suffix" | "skip";
}

export interface BatchRequest {
  operationId: string;
  inputs: number[];
  useSavedDirectory: boolean;
  options: ImageOptions;
}

export interface Problem {
  code: string;
  message: string;
}

export interface PreviewEntry {
  id: number;
  outputPath: string | null;
  error: Problem | null;
  skip: boolean;
  alphaToBackground: boolean;
  reduceDepth: boolean;
}

export interface Preview {
  compatible: number;
  skipped: number;
  entries: PreviewEntry[];
}

export interface Job {
  id: number;
  batchId: number;
  operationId: string;
  engineId: string;
  name: string;
  conversion: { inputBytes: number; options: ImageOptions } | null;
  status:
    | "queued"
    | "running"
    | "cancelling"
    | "succeeded"
    | "failed"
    | "cancelled"
    | "skipped"
    | "interrupted";
  createdAt: number;
  startedAt: number | null;
  finishedAt: number | null;
  error: Problem | null;
  output: { path: string; bytes: number } | null;
  progress?: number;
  replay?: { version: number };
}

export interface Snapshot {
  revision: number;
  jobs: Job[];
  historyError: Problem | null;
}
export type EngineSource = "bundled" | "system" | "manual";
