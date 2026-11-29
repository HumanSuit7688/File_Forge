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
import { Card } from "./components/ui/card";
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
import type { Job, SelectedFile, SelectionUpdate } from "./types";

const destinations = {
  image: "Изображения",
  pdf: "PDF",
  documents: "Документы",
  media: "Видео и аудио",
  data: "Данные",
  unsupported: "Нет доступных операций",
} satisfies Record<SelectedFile["category"], string>;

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
    title: "Работа с файлами",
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
  const [intake, setIntake] = useState<SelectionUpdate>();
  const [images, setImages] = useState<SelectionUpdate>();
  const [incoming, setIncoming] = useState<
    Partial<Record<"pdf" | "documents" | "media" | "data", SelectedFile[]>>
  >({});
  const [fileError, setFileError] = useState("");
  const openFiles = useCallback((files: SelectedFile[], truncated = false) => {
    const kind = files[0]?.category;
    if (!kind || kind === "unsupported") return;
    if (kind === "image") {
      setImages({ files, truncated });
      setPage("home");
      return;
    }
    setIncoming((previous) => ({ ...previous, [kind]: files }));
    if (kind === "pdf") setPdfOpened(true);
    if (kind === "documents") setDocumentsOpened(true);
    if (kind === "media") setMediaOpened(true);
    if (kind === "data") setDataOpened(true);
    setPage(kind);
  }, []);
  const receive = useCallback(
    (update: SelectionUpdate) => {
      const kind = update.files[0]?.category;
      const limit =
        kind === "pdf"
          ? 32
          : kind === "documents"
            ? 50
            : kind === "image"
              ? 100
              : 1;
      setFileError("");
      if (
        !update.truncated &&
        kind &&
        kind !== "unsupported" &&
        update.files.length <= limit &&
        update.files.every((file) => file.category === kind)
      ) {
        setIntake(undefined);
        openFiles(update.files);
      } else if (update.files.length || update.truncated) {
        setIntake(update);
        setPage("home");
      }
    },
    [openFiles],
  );

  useEffect(() => {
    if (phase !== "ready") return;
    let active = true;
    const report = (reason: unknown) => {
      if (active) setFileError(errorText(reason));
    };
    const drop = ipc.listenForFiles((update) => {
      if (active) receive(update);
    });
    const take = () =>
      void ipc.takeExplorerInputs().then((update) => {
        if (active) receive(update);
      }, report);
    const explorer = ipc.listenForExplorer(take);
    void drop.catch(report);
    void explorer.then(take, report);
    return () => {
      active = false;
      for (const listener of [drop, explorer])
        void listener.then(
          (remove) => remove(),
          () => {},
        );
    };
  }, [phase, receive]);

  const pdfFiles = incoming.pdf;
  const documentFiles = incoming.documents;
  const mediaFile = incoming.media?.[0];
  const dataFile = incoming.data?.[0];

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
          <small>FileForge · 1.0.0-rc.3</small>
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
              {fileError && (
                <p role="alert" className="notice">
                  {fileError}
                </p>
              )}
              {page === "home" && (
                <Card className="settings-card">
                  <h2>Перетащите файлы в окно</h2>
                  <Button
                    variant="outline"
                    onClick={() => {
                      void ipc.chooseAnyFiles().then(
                        (update) => {
                          if (update) receive(update);
                        },
                        (reason) => setFileError(errorText(reason)),
                      );
                    }}
                  >
                    Добавить файлы любых типов
                  </Button>
                  {intake && (
                    <>
                      {intake.truncated && (
                        <p role="status">Показаны первые 100 файлов.</p>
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
                                onClick={() => openFiles(group)}
                              >
                                {destinations[kind]} ({group.length})
                              </Button>
                            )
                          );
                        })}
                      </div>
                      <ul className="rows">
                        {intake.files.map((file) => (
                          <li key={file.id}>
                            <div className="job-name">
                              <strong>{file.name}</strong>
                              <small>{destinations[file.category]}</small>
                            </div>
                            {file.category !== "unsupported" && (
                              <Button
                                variant="outline"
                                aria-label={`Открыть ${file.name}`}
                                onClick={() => openFiles([file])}
                              >
                                Открыть
                              </Button>
                            )}
                          </li>
                        ))}
                      </ul>
                    </>
                  )}
                </Card>
              )}
              {imageOperation && (
                <div hidden={page !== "home"}>
                  <Converter
                    operation={imageOperation}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                    incoming={images}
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
                    key={pdfFiles?.[0]?.id}
                    incoming={pdfFiles}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </div>
              )}
              {documentsOpened && (
                <div hidden={page !== "documents"}>
                  <DocumentWorkspace
                    key={documentFiles?.[0]?.id}
                    incoming={documentFiles}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </div>
              )}
              {mediaOpened && (
                <div hidden={page !== "media"}>
                  <MediaWorkspace
                    key={mediaFile?.id}
                    incoming={mediaFile}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </div>
              )}
              {dataOpened && (
                <div hidden={page !== "data"}>
                  <DataWorkspace
                    key={dataFile?.id}
                    incoming={dataFile}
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
