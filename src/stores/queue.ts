import { create } from "zustand";
import type { Snapshot } from "../types";

interface QueueView {
  snapshot: Snapshot;
  receive: (snapshot: Snapshot) => void;
}

export const useQueue = create<QueueView>((set) => ({
  snapshot: { revision: -1, jobs: [], historyError: null },
  receive: (snapshot) =>
    set((state) =>
      snapshot.revision > state.snapshot.revision ? { snapshot } : state,
    ),
}));
