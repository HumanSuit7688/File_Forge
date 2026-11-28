export interface Operation {
  id: string;
  title: string;
  engineId: string;
}

export interface JobRequest {
  operationId: string;
  options: Record<string, never>;
}

export interface Job {
  id: number;
  request: JobRequest;
  engineId: string;
  status: "queued" | "running" | "succeeded" | "failed";
  createdAt: number;
  startedAt: number | null;
  finishedAt: number | null;
  error: { code: string; message: string } | null;
}

export interface Snapshot {
  revision: number;
  jobs: Job[];
}
