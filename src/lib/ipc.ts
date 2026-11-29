import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  BatchRequest,
  DataRequest,
  Job,
  Preview,
  RegisteredOperation,
  SelectionUpdate,
  Settings,
  Snapshot,
  Theme,
} from "../types";

export const ipc = {
  available: isTauri,
  operations: () => invoke<RegisteredOperation[]>("list_operations"),
  snapshot: () => invoke<Snapshot>("queue_snapshot"),
  chooseInputs: () => invoke<SelectionUpdate | null>("pick_inputs"),
  chooseDirectory: () => invoke<Settings | null>("pick_directory"),
  chooseData: () => invoke<SelectionUpdate | null>("pick_data_file"),
  submitData: (request: DataRequest) =>
    invoke<number>("submit_data", { request }),
  preview: (request: BatchRequest) =>
    invoke<Preview>("preview_batch", { request }),
  submit: (request: BatchRequest) =>
    invoke<number>("submit_batch", { request }),
  cancel: (id: number) => invoke<void>("cancel_job", { id }),
  reveal: (id: number) => invoke<void>("show_result", { id }),
  settings: () => invoke<Settings>("settings"),
  setTheme: (theme: Theme) => invoke<void>("set_theme", { theme }),
  history: () => invoke<Job[]>("history"),
  clearHistory: () => invoke<void>("clear_history"),
  listen: (receive: (snapshot: Snapshot) => void) =>
    listen<Snapshot>("queue-changed", (event) => receive(event.payload)),
  listenForFiles: (receive: (files: SelectionUpdate) => void) =>
    listen<SelectionUpdate>("inputs-dropped", (event) =>
      receive(event.payload),
    ),
};
