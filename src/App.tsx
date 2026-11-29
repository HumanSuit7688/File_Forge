import { useCallback, useEffect, useState } from "react";
import {
  Braces,
  ChevronRight,
  CircleAlert,
  FileStack,
  Film,
  Files,
  FileText,
  History,
  Home,
  ListOrdered,
  Moon,
  Settings2,
  Workflow,
  Sun,
} from "lucide-react";
import { Button } from "./components/ui/button";
import { Converter } from "./Converter";
import { DataWorkspace } from "./data/Workspace";
import { AutomationWorkspace } from "./automation/Workspace";
import { SettingsPage } from "./automation/SettingsPage";
import { Jobs } from "./Jobs";
import { PdfWorkspace } from "./pdf/PdfWorkspace";
import { DocumentWorkspace } from "./documents/Workspace";
import { MediaWorkspace } from "./media/Workspace";
import { ipc } from "./lib/ipc";
import { useWorkspace, errorText } from "./lib/use-workspace";
import { useQueue } from "./stores/queue";
import type { Job } from "./types";

function HistoryPage({ onRepeat }: { onRepeat: () => void }) {
  const [jobs, setJobs] = useState<Job[]>();
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let active = true;
    void ipc.history().then(
      (rows) => {
        if (active) setJobs(rows);
      },
      (error) => {
        if (active) setError(errorText(error));
      },
    );
    return () => {
      active = false;
    };
  }, []);
  async function clear() {
    setBusy(true);
    setError("");
    try {
      await ipc.clearHistory();
      setJobs(await ipc.history());
      setConfirm(false);
    } catch (error) {
      setError(errorText(error));
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      {error && (
        <p role="alert" className="notice">
          {error}
        </p>
      )}
      {!jobs && !error && <p role="status">Загружаем историю…</p>}
      {jobs && (
        <>
          {jobs.length > 0 && (
            <div className="history-actions">
              {confirm ? (
                <>
                  <p>
                    Удалить записи истории? Сохранённые файлы останутся на
                    диске.
                  </p>
                  <Button
                    variant="outline"
                    disabled={busy}
                    onClick={() => setConfirm(false)}
                  >
                    Назад
                  </Button>
                  <Button disabled={busy} onClick={() => void clear()}>
                    Удалить записи
                  </Button>
                </>
              ) : (
                <Button variant="outline" onClick={() => setConfirm(true)}>
                  Очистить историю
                </Button>
              )}
            </div>
          )}
          <Jobs jobs={jobs} history onRepeat={onRepeat} />
        </>
      )}
    </>
  );
}

const pages = [
  {
    id: "home",
    label: "Главная",
    title: "Конвертация изображений",
    icon: Home,
  },
  { id: "pdf", label: "PDF", title: "Работа с PDF", icon: FileText },
  {
    id: "documents",
    label: "Документы",
    title: "Конвертация документов",
    icon: Files,
  },
  { id: "media", label: "Видео и аудио", title: "Видео и аудио", icon: Film },
  { id: "data", label: "Данные", title: "Конвертация данных", icon: Braces },
  {
    id: "automation",
    label: "Автоматизация",
    title: "Пресеты и цепочки",
    icon: Workflow,
  },
  { id: "queue", label: "Очередь", title: "Очередь задач", icon: ListOrdered },
  { id: "history", label: "История", title: "История", icon: History },
  { id: "settings", label: "Настройки", title: "Настройки", icon: Settings2 },
] as const;

export function App() {
  const [page, setPage] = useState<(typeof pages)[number]["id"]>("home");
  const [pdfOpened, setPdfOpened] = useState(false);
  const [documentsOpened, setDocumentsOpened] = useState(false);
  const [mediaOpened, setMediaOpened] = useState(false);
  const [dataOpened, setDataOpened] = useState(false);
  const [automationOpened, setAutomationOpened] = useState(false);
  const [systemDark, setSystemDark] = useState(
    () => matchMedia("(prefers-color-scheme: dark)").matches,
  );
  const { operations, settings, setSettings, phase, error, reconnect } =
    useWorkspace();
  const snapshot = useQueue((s) => s.snapshot);
  const [themeError, setThemeError] = useState("");
  const dark =
    settings.theme === "dark" || (settings.theme !== "light" && systemDark);
  const current = pages.find((item) => item.id === page) ?? pages[0];
  const imageOperation = operations.find((operation) => "targets" in operation);
  const dataDirections = operations.filter((operation) => "input" in operation);
  const goHome = useCallback(() => setPage("home"), []);

  useEffect(() => {
    const media = matchMedia("(prefers-color-scheme: dark)");
    const update = () => setSystemDark(media.matches);
    media.addEventListener("change", update);
    return () => media.removeEventListener("change", update);
  }, []);
  useEffect(() => {
    document.documentElement.dataset.theme = dark ? "dark" : "light";
  }, [dark]);

  async function switchTheme() {
    const theme = dark ? "light" : "dark";
    setThemeError("");
    try {
      if (ipc.available()) await ipc.setTheme(theme);
      setSettings((previous) => ({ ...previous, theme }));
    } catch (error) {
      setThemeError(errorText(error));
    }
  }

  return (
    <div className="shell">
      <a className="skip-link" href="#workspace-main">
        Перейти к содержимому
      </a>
      <aside className="rail">
        <div className="brand">
          <span>
            <FileStack size={26} />
          </span>
          FileForge
        </div>
        <nav aria-label="Навигация">
          {pages.map((item) => (
            <button
              key={item.id}
              aria-current={page === item.id ? "page" : undefined}
              onClick={() => {
                if (item.id === "pdf") setPdfOpened(true);
                if (item.id === "documents") setDocumentsOpened(true);
                if (item.id === "media") setMediaOpened(true);
                if (item.id === "data") setDataOpened(true);
                if (item.id === "automation") setAutomationOpened(true);
                setPage(item.id);
              }}
            >
              <item.icon />
              {item.label}
            </button>
          ))}
        </nav>
        <div className="rail-bottom">
          <button onClick={() => void switchTheme()}>
            {dark ? <Sun /> : <Moon />}
            {dark ? "Светлая тема" : "Тёмная тема"}
          </button>
          <small>FileForge · 1.0.0-rc.2</small>
        </div>
      </aside>
      <div className="workspace">
        <header className="topbar">
          <span>FileForge</span>
          <ChevronRight size={14} />
          {current.label}
        </header>
        <main id="workspace-main" tabIndex={-1}>
          <h1>{current.title}</h1>
          {phase === "loading" && (
            <p role="status" className="notice">
              Подключение к ядру…
            </p>
          )}
          {error && (
            <div className="notice" role="alert">
              <CircleAlert size={19} />
              <div>
                <strong>Ядро недоступно</strong>
                <p>{error}</p>
              </div>
              <Button variant="outline" onClick={reconnect}>
                Повторить
              </Button>
            </div>
          )}
          {themeError && (
            <p role="alert" className="notice">
              {themeError}
            </p>
          )}
          {phase === "ready" && (
            <>
              {imageOperation && (
                <div hidden={page !== "home"}>
                  <Converter
                    operation={imageOperation}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                    onDrop={goHome}
                  />
                </div>
              )}
              {page === "queue" && (
                <>
                  {snapshot.historyError && (
                    <p role="alert" className="notice">
                      {snapshot.historyError.message}
                    </p>
                  )}
                  <Jobs jobs={[...snapshot.jobs].reverse()} />
                </>
              )}
              {pdfOpened && (
                <div hidden={page !== "pdf"}>
                  <PdfWorkspace
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </div>
              )}
              {documentsOpened && (
                <div hidden={page !== "documents"}>
                  <DocumentWorkspace
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </div>
              )}
              {mediaOpened && (
                <div hidden={page !== "media"}>
                  <MediaWorkspace
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </div>
              )}
              {dataOpened && (
                <div hidden={page !== "data"}>
                  <DataWorkspace
                    directions={dataDirections}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </div>
              )}
              {automationOpened && (
                <div hidden={page !== "automation"}>
                  <AutomationWorkspace
                    directions={dataDirections}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </div>
              )}
              {page === "history" && (
                <HistoryPage onRepeat={() => setPage("queue")} />
              )}
              {page === "settings" && (
                <SettingsPage settings={settings} update={setSettings} />
              )}
            </>
          )}
        </main>
      </div>
    </div>
  );
}
