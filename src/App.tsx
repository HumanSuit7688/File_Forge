import { useEffect, useState } from "react";
import {
  Activity,
  ArrowRight,
  CheckCircle2,
  ChevronRight,
  CircleAlert,
  FileStack,
  FlaskConical,
  Home,
  Layers3,
  ListOrdered,
  Loader2,
  Moon,
  Play,
  Sun,
} from "lucide-react";
import { Button } from "./components/ui/button";
import { Card } from "./components/ui/card";
import { useWorkspace } from "./lib/use-workspace";
import { useQueue } from "./stores/queue";
import type { Job, Operation } from "./types";

const statusText = {
  queued: "В очереди",
  running: "Выполняется",
  succeeded: "Завершено",
  failed: "Ошибка",
};

function Jobs({ jobs, operations }: { jobs: Job[]; operations: Operation[] }) {
  if (!jobs.length)
    return (
      <div className="empty">
        <span className="empty-icon">
          <Layers3 size={28} />
        </span>
        <h3>Очередь пуста</h3>
        <p>Здесь появятся задачи текущего сеанса.</p>
      </div>
    );
  return (
    <ol className="rows">
      {jobs.map((job) => (
        <li key={job.id}>
          <span className="job-icon">
            <Activity size={19} />
          </span>
          <div className="job-name">
            <strong>
              {operations.find((op) => op.id === job.request.operationId)
                ?.title ?? job.request.operationId}
            </strong>
            <small>
              № {job.id} · {new Date(job.createdAt).toLocaleTimeString("ru-RU")}
            </small>
            {job.error && <p>{job.error.message}</p>}
          </div>
          <span className={"status " + job.status}>
            {job.status === "succeeded" ? (
              <CheckCircle2 size={15} />
            ) : job.status === "failed" ? (
              <CircleAlert size={15} />
            ) : (
              <Loader2 size={15} />
            )}{" "}
            {statusText[job.status]}
          </span>
        </li>
      ))}
    </ol>
  );
}

export function App() {
  const [page, setPage] = useState<"home" | "queue">("home");
  const [dark, setDark] = useState(
    () => matchMedia("(prefers-color-scheme: dark)").matches,
  );
  useEffect(() => {
    document.documentElement.dataset.theme = dark ? "dark" : "light";
  }, [dark]);
  const { operations, phase, error, submitting, submit, reconnect } =
    useWorkspace();
  const snapshot = useQueue((s) => s.snapshot);
  const jobs = [...snapshot.jobs].reverse();
  const home = page === "home";
  return (
    <div className="shell">
      <aside className="rail">
        <div className="brand">
          <span>
            <FileStack size={26} />
          </span>
          FileForge
        </div>
        <nav aria-label="Навигация">
          <button
            aria-current={home ? "page" : undefined}
            onClick={() => setPage("home")}
          >
            <Home />
            Главная
          </button>
          <button
            aria-current={!home ? "page" : undefined}
            onClick={() => setPage("queue")}
          >
            <ListOrdered />
            Очередь
          </button>
        </nav>
        <div className="rail-bottom">
          <button onClick={() => setDark(!dark)}>
            {dark ? <Sun /> : <Moon />}
            {dark ? "Светлая тема" : "Тёмная тема"}
          </button>
          <small>FileForge · 0.0.1</small>
        </div>
      </aside>
      <div className="workspace">
        <header className="topbar">
          <span>FileForge</span>
          <ChevronRight size={14} />
          {home ? "Главная" : "Очередь"}
        </header>
        <main>
          <h1>{home ? "Рабочая область" : "Очередь задач"}</h1>
          {phase === "loading" && (
            <p role="status" className="notice">
              Подключение к ядру…
            </p>
          )}
          {error && (
            <div className="notice" role="alert">
              <CircleAlert size={19} />
              <div>
                <strong>
                  {phase === "error" ? "Ядро недоступно" : "Ошибка запуска"}
                </strong>
                <p>{error}</p>
              </div>
              {phase === "error" && (
                <Button variant="outline" onClick={reconnect}>
                  Повторить
                </Button>
              )}
            </div>
          )}
          {home && phase === "ready" && (
            <section aria-labelledby="operations">
              <h2 id="operations">Доступные операции</h2>
              {operations.length === 0 ? (
                <Card className="empty">
                  <FileStack />
                  <h3>Пока нет доступных операций</h3>
                  <p>В этой сборке файловые инструменты ещё не подключены.</p>
                </Card>
              ) : (
                operations.map((op) => (
                  <article key={op.id} className="tool-card">
                    <div className="tool-glyph">
                      <FlaskConical size={30} strokeWidth={1.5} />
                    </div>
                    <div>
                      <small>Диагностика разработки</small>
                      <h3>{op.title}</h3>
                      <p>
                        Проверяет передачу параметров задачи через ядро Rust.
                      </p>
                      <Button
                        disabled={submitting}
                        onClick={() => void submit(op.id)}
                      >
                        <Play size={15} />
                        Запустить проверку
                      </Button>
                    </div>
                  </article>
                ))
              )}
            </section>
          )}
          {phase === "ready" && (
            <section aria-labelledby="queue">
              <div className="section-head">
                <h2 id="queue">
                  {home ? "Последние задачи" : "Текущий сеанс"}
                </h2>
                {home && (
                  <button
                    className="text-button"
                    onClick={() => setPage("queue")}
                  >
                    Вся очередь <ArrowRight size={15} />
                  </button>
                )}
              </div>
              <Card aria-live="polite">
                <Jobs
                  jobs={home ? jobs.slice(0, 3) : jobs}
                  operations={operations}
                />
              </Card>
            </section>
          )}
        </main>
      </div>
    </div>
  );
}
