import { useState } from "react";
import {
  CheckCircle2,
  CircleAlert,
  Clock3,
  FileImage,
  Film,
  FolderOpen,
  Layers3,
  Loader2,
} from "lucide-react";
import { Button } from "./components/ui/button";
import { Card } from "./components/ui/card";
import { ipc } from "./lib/ipc";
import { errorText } from "./lib/use-workspace";
import type { Job } from "./types";

export const jobStatusLabels: Record<Job["status"], string> = {
  queued: "В очереди",
  running: "Выполняется",
  cancelling: "Отменяется",
  succeeded: "Сохранено",
  failed: "Ошибка",
  cancelled: "Отменено",
  skipped: "Пропущено",
  interrupted: "Прервано",
};

function size(bytes: number) {
  if (bytes < 1024) return `${bytes} Б`;
  const unit = bytes >= 1048576 ? 1048576 : 1024;
  return `${(bytes / unit).toLocaleString("ru-RU", { maximumFractionDigits: 1 })} ${unit === 1024 ? "КиБ" : "МиБ"}`;
}

export function Jobs({
  jobs,
  history = false,
  onRepeat,
}: {
  jobs: Job[];
  history?: boolean;
  onRepeat?: () => void;
}) {
  const [error, setError] = useState("");
  const [repeating, setRepeating] = useState<number | null>(null);
  const grouped = new Map<number, Job[]>();
  for (const job of jobs) {
    const group = grouped.get(job.batchId);
    if (group) group.push(job);
    else grouped.set(job.batchId, [job]);
  }

  async function act(action: () => Promise<void>) {
    setError("");
    try {
      await action();
    } catch (reason) {
      setError(errorText(reason));
    }
  }

  if (!jobs.length)
    return (
      <Card>
        <div className="empty">
          <span className="empty-icon">
            <Layers3 size={26} />
          </span>
          <h3>{history ? "История пуста" : "Очередь пуста"}</h3>
          <p>
            {history
              ? "Здесь появятся законченные конвертации."
              : "Выберите файлы и запустите операцию."}
          </p>
        </div>
      </Card>
    );
  return (
    <div className="batches">
      {error && (
        <p className="notice" role="alert">
          {error}
        </p>
      )}
      {[...grouped].map(([batch, group]) => {
        const count = (status: Job["status"]) =>
          group.filter((job) => job.status === status).length;
        return (
          <Card key={batch}>
            <div className="batch-head">
              <h2>Пакет №{batch}</h2>
              <p>
                Сохранено: {count("succeeded")} · Пропущено: {count("skipped")}{" "}
                · Ошибок: {count("failed")}
              </p>
            </div>
            <ul className="rows">
              {group.map((job) => (
                <li key={job.id}>
                  <span className="job-icon">
                    {job.engineId === "ffmpeg" ? (
                      <Film size={17} />
                    ) : (
                      <FileImage size={17} />
                    )}
                  </span>
                  <div className="job-name">
                    <strong>{job.name}</strong>
                    {job.output && (
                      <>
                        <p className="path" title={job.output.path}>
                          {job.output.path}
                        </p>
                        <small>
                          {job.conversion &&
                            `${size(job.conversion.inputBytes)} → `}
                          {size(job.output.bytes)}
                        </small>
                      </>
                    )}
                    {history &&
                      (job.conversion || job.replay?.version === 1) && (
                        <Button
                          variant="outline"
                          disabled={repeating !== null}
                          aria-label={`Повторить: ${job.name}`}
                          onClick={() =>
                            void act(async () => {
                              setRepeating(job.id);
                              try {
                                await ipc.repeatJob(job.id);
                                onRepeat?.();
                              } finally {
                                setRepeating(null);
                              }
                            })
                          }
                        >
                          Повторить
                        </Button>
                      )}
                    {history && job.finishedAt && (
                      <small>
                        {new Date(job.finishedAt).toLocaleString("ru-RU")}
                      </small>
                    )}
                    {job.error && (
                      <p className="problem">{job.error.message}</p>
                    )}
                    {job.status === "running" && job.progress !== undefined && (
                      <div className="job-progress">
                        <progress
                          value={job.progress}
                          max={100}
                          aria-label={`Ход обработки ${job.name}`}
                        />
                        <small>{job.progress} %</small>
                      </div>
                    )}
                    {job.status === "skipped" && (
                      <small>Имя файла занято.</small>
                    )}
                  </div>
                  <div className="job-actions">
                    <span className={`status ${job.status}`}>
                      {job.status === "succeeded" ? (
                        <CheckCircle2 size={15} />
                      ) : job.status === "failed" ? (
                        <CircleAlert size={15} />
                      ) : job.status === "running" ||
                        job.status === "cancelling" ? (
                        <Loader2 size={15} className="animate-spin" />
                      ) : (
                        <Clock3 size={15} />
                      )}
                      {jobStatusLabels[job.status]}
                    </span>
                    {(job.status === "queued" || job.status === "running") && (
                      <Button
                        variant="outline"
                        onClick={() => void act(() => ipc.cancel(job.id))}
                      >
                        Отменить
                      </Button>
                    )}
                    {job.output && (
                      <Button
                        variant="outline"
                        onClick={() => void act(() => ipc.reveal(job.id))}
                      >
                        <FolderOpen size={15} /> В Проводнике
                      </Button>
                    )}
                  </div>
                </li>
              ))}
            </ul>
          </Card>
        );
      })}
    </div>
  );
}
