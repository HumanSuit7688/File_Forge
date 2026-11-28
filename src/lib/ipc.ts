import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { JobRequest, Operation, Snapshot } from "../types";

export const ipc = {
  available: isTauri,
  operations: () => invoke<Operation[]>("list_operations"),
  snapshot: () => invoke<Snapshot>("queue_snapshot"),
  submit: (request: JobRequest) => invoke<number>("submit_job", { request }),
  listen: (receive: (snapshot: Snapshot) => void) =>
    listen<Snapshot>("queue-changed", (event) => receive(event.payload)),
};
