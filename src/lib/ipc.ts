import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  BatchRequest,
  DataRequest,
  ArchiveRequest,
  Job,
  Parallelism,
  Preset,
  Preview,
  Recipe,
  RecipeRequest,
  RegisteredOperation,
  SelectionUpdate,
  Settings,
  Snapshot,
  Theme,
} from "../types";

export const ipc = {
  available: isTauri,
  licenses: () => invoke<LicenseSummary[]>("licenses"),
  licenseText: (id: LicenseId) => invoke<string>("license_text", { id }),
  operations: () => invoke<RegisteredOperation[]>("list_operations"),
  snapshot: () => invoke<Snapshot>("queue_snapshot"),
  chooseInputs: () => invoke<SelectionUpdate | null>("pick_inputs"),
  submitArchive: (request: ArchiveRequest) =>
    invoke<number>("submit_archive", { request }),
  chooseAnyFiles: () => invoke<SelectionUpdate | null>("pick_any_files"),
  chooseDirectory: () => invoke<Settings | null>("pick_directory"),
  chooseData: () => invoke<SelectionUpdate | null>("pick_data_file"),
  chooseRecipeInput: () => invoke<SelectionUpdate | null>("pick_recipe_input"),
  previewRecipe: (request: RecipeRequest) =>
    invoke<string>("preview_recipe", { request }),
  submitRecipe: (request: RecipeRequest) =>
    invoke<number>("submit_recipe", { request }),
  presets: () => invoke<Preset[]>("presets"),
  savePreset: (name: string, recipe: Recipe) =>
    invoke<number>("save_preset", { name, recipe }),
  removePreset: (id: number) => invoke<void>("remove_preset", { id }),
  repeatJob: (id: number) => invoke<number>("repeat_job", { id }),
  setParallelism: (policy: Parallelism) =>
    invoke<Settings>("set_parallelism", { policy }),
  takeExplorerInputs: () => invoke<SelectionUpdate>("take_explorer_inputs"),
  listenForExplorer: (receive: () => void) =>
    listen("explorer-selection-ready", receive),
  submitData: (request: DataRequest) =>
    invoke<number>("submit_data", { request }),
  preview: (request: BatchRequest) =>
    invoke<Preview>("preview_batch", { request }),
  imageThumbnail: (id: number) => invoke<string>("image_thumbnail", { id }),
  submit: (request: BatchRequest) =>
    invoke<number>("submit_batch", { request }),
  cancel: (id: number) => invoke<void>("cancel_job", { id }),
  reveal: (id: number) => invoke<void>("show_result", { id }),
  settings: () => invoke<Settings>("settings"),
  dismissTour: () => invoke<void>("dismiss_tour"),
  setTheme: (theme: Theme) => invoke<void>("set_theme", { theme }),
  history: () => invoke<Job[]>("history"),
  recentHistory: () => invoke<Job[]>("recent_history"),
  clearHistory: () => invoke<void>("clear_history"),
  listen: (receive: (snapshot: Snapshot) => void) =>
    listen<Snapshot>("queue-changed", (event) => receive(event.payload)),
  listenForFiles: (receive: (files: SelectionUpdate) => void) =>
    listen<SelectionUpdate>("inputs-dropped", (event) =>
      receive(event.payload),
    ),
};

type LicenseId =
  "application" | "qpdf" | "pdfium" | "libreoffice" | "pandoc" | "ffmpeg";

export interface LicenseSummary {
  id: LicenseId;
  title: string;
  available: boolean;
}
