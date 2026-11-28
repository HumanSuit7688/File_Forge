import { describe, expect, it } from "vitest";
import type { Job, Snapshot } from "../types";
import { useQueue } from "./queue";

describe("Rust queue contract", () => {
  it("ignores snapshots older than the most recent revision", () => {
    const job: Job = {
      id: 1,
      batchId: 1,
      name: "image.png",
      operationId: "image.convert",
      engineId: "rust.image",
      conversion: null,
      status: "succeeded",
      createdAt: 0,
      startedAt: 1,
      finishedAt: 2,
      error: null,
      output: { path: "D:/images/image.jpg", bytes: 100 },
    };
    const blank: Snapshot = { revision: 0, jobs: [], historyError: null };
    const { receive } = useQueue.getState();
    receive({ ...blank, revision: 3, jobs: [job] });
    receive(blank);
    receive({ ...blank, revision: 3 });
    expect(useQueue.getState().snapshot.jobs).toEqual([job]);
    receive({ ...blank, revision: 7 });
    expect(useQueue.getState().snapshot).toEqual({ ...blank, revision: 7 });
  });
});
