import { describe, expect, it } from "vitest";
import fixture from "../../tests/fixtures/diagnostic-request.json";
import type { Job, JobRequest } from "../types";
import { useQueue } from "./queue";

describe("Rust queue contract", () => {
  it("keeps the freshest full snapshot across initial load and reconnection", () => {
    const request: JobRequest = fixture;
    const job: Job = {
      id: 1,
      request,
      status: "succeeded",
      engineId: "dev.serde",
      createdAt: 0,
      startedAt: 1,
      finishedAt: 2,
      error: null,
    };
    const { receive } = useQueue.getState();
    receive({ revision: 3, jobs: [job] });
    receive({ revision: 0, jobs: [] });
    receive({ revision: 3, jobs: [] });
    expect(useQueue.getState().snapshot.jobs).toEqual([job]);
    receive({ revision: 7, jobs: [] });
    expect(useQueue.getState().snapshot).toEqual({ revision: 7, jobs: [] });
  });
});
