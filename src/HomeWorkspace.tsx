import { useEffect, useState } from "react";
import {
  ArrowUpRight,
  FileSearch,
  Files,
  FileText,
  Film,
  FolderOpen,
  History,
  Image,
  Upload,
} from "lucide-react";
import { Button } from "./components/ui/button";
import { Card } from "./components/ui/card";
import { jobStatusLabels } from "./Jobs";
import { ipc } from "./lib/ipc";
import { errorText } from "./lib/use-workspace";
import type { Job, SelectedFile, SelectionUpdate } from "./types";

const destinations = {
  image: "Изображения",
  pdf: "PDF",
  documents: "Документы",
  media: "Видео и аудио",
  data: "Данные",
  archive: "Архивы",
  unsupported: "Нет доступных операций",
} satisfies Record<SelectedFile["category"], string>;

const shortcuts = [
  { id: "pdf", icon: FileText },
  { id: "image", icon: Image },
  { id: "documents", icon: Files },
  { id: "media", icon: Film },
] as const;

const recentDate = new Intl.DateTimeFormat("ru-RU", {
  day: "numeric",
  month: "short",
  hour: "2-digit",
  minute: "2-digit",
});

interface Props {
  intake?: SelectionUpdate;
  finishedJobs: number;
  imageAvailable: boolean;
  onReceive: (update: SelectionUpdate) => void;
  onOpenFiles: (files: SelectedFile[]) => void;
  onOpenPage: (page: (typeof shortcuts)[number]["id"] | "history") => void;
}

export function HomeWorkspace({
  intake,
  finishedJobs,
  imageAvailable,
  onReceive,
  onOpenFiles,
  onOpenPage,
}: Props) {
  const [recent, setRecent] = useState<Job[]>();
  const [historyError, setHistoryError] = useState("");
  const [actionError, setActionError] = useState("");
  const [picking, setPicking] = useState(false);
  const [selection, setSelection] = useState<{
    type: "file" | "job";
    id: number;
  }>();
  const file =
    selection?.type === "file"
      ? intake?.files.find((file) => file.id === selection.id)
      : undefined;
  const job =
    selection?.type === "job"
      ? recent?.find((job) => job.id === selection.id)
      : undefined;

  useEffect(() => {
    let active = true;
    void ipc.recentHistory().then(
      (jobs) => {
        if (active) {
          setHistoryError("");
          setRecent(jobs);
        }
      },
      (error) => {
        if (active) setHistoryError(errorText(error));
      },
    );
    return () => {
      active = false;
    };
  }, [finishedJobs]);

  async function pick() {
    setPicking(true);
    setActionError("");
    try {
      const update = await ipc.chooseAnyFiles();
      if (update) onReceive(update);
    } catch (error) {
      setActionError(errorText(error));
    } finally {
      setPicking(false);
    }
  }

  return (
    <div className="perron-grid">
      <div className="home-content">
        <div className="home-dropzone" data-tour-target="dropzone">
          <Upload size={42} strokeWidth={1.7} aria-hidden="true" />
          <h2>Перетащите файлы сюда</h2>
          <Button disabled={picking} onClick={() => void pick()}>
            Добавить файлы
          </Button>
        </div>
        {actionError && (
          <p role="alert" className="notice">
            {actionError}
          </p>
        )}
        <div
          className="home-shortcuts"
          data-tour-target="shortcuts"
          aria-label="Быстрые действия"
          role="group"
        >
          {shortcuts
            .filter(({ id }) => id !== "image" || imageAvailable)
            .map(({ id, icon: Icon }) => (
              <Button key={id} variant="outline" onClick={() => onOpenPage(id)}>
                <Icon size={18} aria-hidden="true" /> {destinations[id]}
              </Button>
            ))}
        </div>
        {intake && (
          <section className="home-section" aria-labelledby="intake-heading">
            <h2 id="intake-heading">Добавленные файлы</h2>
            {intake.truncated && (
              <p role="status" className="muted">
                Показаны первые 100 файлов.
              </p>
            )}
            <div className="engine-actions">
              {(
                [
                  ["image", 100],
                  ["pdf", 32],
                  ["documents", 50],
                ] as const
              ).map(([kind, limit]) => {
                const group = intake.files.filter(
                  (file) => file.category === kind,
                );
                return (
                  group.length > 1 &&
                  group.length <= limit && (
                    <Button
                      key={kind}
                      variant="outline"
                      onClick={() => onOpenFiles(group)}
                    >
                      {destinations[kind]} ({group.length})
                    </Button>
                  )
                );
              })}
            </div>
            <Card>
              <ul className="rows home-rows">
                {intake.files.map((file) => (
                  <li key={file.id}>
                    <button
                      className="file-choice"
                      aria-pressed={
                        selection?.type === "file" && selection.id === file.id
                      }
                      onClick={() =>
                        setSelection({ type: "file", id: file.id })
                      }
                    >
                      <FileText size={18} aria-hidden="true" />
                      <span className="job-name">
                        <strong>{file.name}</strong>
                        <small>{destinations[file.category]}</small>
                      </span>
                    </button>
                    {file.category !== "unsupported" && (
                      <Button
                        variant="outline"
                        aria-label={`Открыть ${file.name}`}
                        onClick={() => onOpenFiles([file])}
                      >
                        Открыть
                      </Button>
                    )}
                  </li>
                ))}
              </ul>
            </Card>
          </section>
        )}
        <section className="home-section" aria-labelledby="recent-heading">
          <div className="section-head">
            <h2 id="recent-heading">Недавние операции</h2>
            <button
              className="text-button"
              onClick={() => onOpenPage("history")}
            >
              Вся история <ArrowUpRight size={14} aria-hidden="true" />
            </button>
          </div>
          <Card>
            {historyError ? (
              <p role="alert" className="home-empty">
                {historyError}
              </p>
            ) : recent?.length ? (
              <ul className="rows home-rows">
                {recent.map((job) => (
                  <li key={job.id}>
                    <button
                      className="file-choice"
                      aria-pressed={
                        selection?.type === "job" && selection.id === job.id
                      }
                      onClick={() => setSelection({ type: "job", id: job.id })}
                    >
                      <FileText size={18} aria-hidden="true" />
                      <span className="job-name">
                        <strong>{job.name}</strong>
                        <small>{jobStatusLabels[job.status]}</small>
                      </span>
                      <small className="muted recent-date">
                        {recentDate.format(job.finishedAt ?? job.createdAt)}
                      </small>
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="home-empty">
                <History size={18} aria-hidden="true" />{" "}
                {recent
                  ? "Здесь появятся завершённые операции."
                  : "Загружаем историю…"}
              </p>
            )}
          </Card>
        </section>
      </div>
      <aside
        className={`home-inspector card${file || job ? " has-selection" : ""}`}
        aria-label="Свойства файла"
      >
        {file || job ? (
          <>
            <FileText size={25} aria-hidden="true" />
            <h2>{file?.name ?? job?.name}</h2>
            {file && <p className="muted">{destinations[file.category]}</p>}
            {job && <p className="muted">{jobStatusLabels[job.status]}</p>}
            {(file?.path || job?.output) && (
              <p className="path">{file?.path ?? job?.output?.path}</p>
            )}
            {job?.error && <p className="problem">{job.error.message}</p>}
            {job?.output && (
              <Button
                variant="outline"
                onClick={() => {
                  setActionError("");
                  void ipc
                    .reveal(job.id)
                    .catch((error) => setActionError(errorText(error)));
                }}
              >
                <FolderOpen size={16} aria-hidden="true" /> В Проводнике
              </Button>
            )}
          </>
        ) : (
          <>
            <FileSearch size={44} strokeWidth={1.5} aria-hidden="true" />
            <p>Выберите файл для просмотра свойств</p>
          </>
        )}
      </aside>
    </div>
  );
}
