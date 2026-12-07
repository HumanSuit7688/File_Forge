import { lazy, Suspense, useCallback, useEffect, useState } from "react";
import type { ReactNode } from "react";
import {
  Braces,
  Archive,
  ChevronRight,
  CircleAlert,
  FileStack,
  Film,
  Files,
  FileText,
  GraduationCap,
  History,
  Home,
  Image,
  ListOrdered,
  Moon,
  Settings2,
  Workflow,
  Sun,
} from "lucide-react";
import { Button } from "./components/ui/button";
import { HomeWorkspace } from "./HomeWorkspace";
import { AppTour } from "./tour/AppTour";
import { Jobs } from "./Jobs";
import { ipc } from "./lib/ipc";
import { useWorkspace, errorText } from "./lib/use-workspace";
import { useQueue } from "./stores/queue";
import type { Job, SelectedFile, SelectionUpdate } from "./types";

const ArchiveWorkspace = lazy(() =>
  import("./archives/Workspace").then((module) => ({
    default: module.ArchiveWorkspace,
  })),
);
const Converter = lazy(() =>
  import("./Converter").then((module) => ({ default: module.Converter })),
);
const DataWorkspace = lazy(() =>
  import("./data/Workspace").then((module) => ({
    default: module.DataWorkspace,
  })),
);
const AutomationWorkspace = lazy(() =>
  import("./automation/Workspace").then((module) => ({
    default: module.AutomationWorkspace,
  })),
);
const SettingsPage = lazy(() =>
  import("./automation/SettingsPage").then((module) => ({
    default: module.SettingsPage,
  })),
);
const PdfWorkspace = lazy(() =>
  import("./pdf/PdfWorkspace").then((module) => ({
    default: module.PdfWorkspace,
  })),
);
const DocumentWorkspace = lazy(() =>
  import("./documents/Workspace").then((module) => ({
    default: module.DocumentWorkspace,
  })),
);
const MediaWorkspace = lazy(() =>
  import("./media/Workspace").then((module) => ({
    default: module.MediaWorkspace,
  })),
);

function WorkspacePanel({
  visible,
  children,
}: {
  visible: boolean;
  children: ReactNode;
}) {
  return (
    <div hidden={!visible}>
      <Suspense fallback={<p role="status">Загружаем раздел…</p>}>
        {children}
      </Suspense>
    </div>
  );
}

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
  {
    id: "image",
    label: "Изображения",
    title: "Конвертация изображений",
    icon: Image,
  },
  { id: "pdf", label: "PDF", title: "Работа с PDF", icon: FileText },
  {
    id: "documents",
    label: "Документы",
    title: "Конвертация документов",
    icon: Files,
  },
  { id: "media", label: "Видео и аудио", title: "Видео и аудио", icon: Film },
  { id: "archive", label: "Архивы", title: "Работа с архивами", icon: Archive },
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

type Page = (typeof pages)[number]["id"];

export function App() {
  const [page, setPage] = useState<Page>("home");
  const [imageOpened, setImageOpened] = useState(false);
  const [pdfOpened, setPdfOpened] = useState(false);
  const [documentsOpened, setDocumentsOpened] = useState(false);
  const [mediaOpened, setMediaOpened] = useState(false);
  const [dataOpened, setDataOpened] = useState(false);
  const [archiveOpened, setArchiveOpened] = useState(false);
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
    Partial<
      Record<"pdf" | "documents" | "media" | "data" | "archive", SelectedFile[]>
    >
  >({});
  const [fileError, setFileError] = useState("");
  const [intakeReady, setIntakeReady] = useState(false);
  const [tour, setTour] = useState<"manual" | "closed" | null>(null);
  const [tourError, setTourError] = useState("");
  const tourOpen =
    tour === "manual" ||
    (tour === null &&
      phase === "ready" &&
      intakeReady &&
      page === "home" &&
      !settings.tourDismissed);
  const visiblePage = tourOpen ? "home" : page;
  const finishedJobs = snapshot.jobs.filter(
    (job) => job.finishedAt !== null,
  ).length;

  function openPage(next: Page) {
    if (next === "image") setImageOpened(true);
    if (next === "pdf") setPdfOpened(true);
    if (next === "documents") setDocumentsOpened(true);
    if (next === "media") setMediaOpened(true);
    if (next === "data") setDataOpened(true);
    if (next === "archive") setArchiveOpened(true);
    if (next === "automation") setAutomationOpened(true);
    setPage(next);
  }

  const openFiles = useCallback((files: SelectedFile[], truncated = false) => {
    const kind = files[0]?.category;
    if (!kind || kind === "unsupported") return;
    if (kind === "image") {
      setImages({ files, truncated });
      setImageOpened(true);
      setPage("image");
      return;
    }
    setIncoming((previous) => ({ ...previous, [kind]: files }));
    if (kind === "pdf") setPdfOpened(true);
    if (kind === "documents") setDocumentsOpened(true);
    if (kind === "media") setMediaOpened(true);
    if (kind === "data") setDataOpened(true);
    if (kind === "archive") setArchiveOpened(true);
    setPage(kind);
  }, []);
  const receive = useCallback(
    (update: SelectionUpdate) => {
      const kind = update.files[0]?.category;
      if (update.files.length || update.truncated) setTour("closed");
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
      ipc.takeExplorerInputs().then(
        (update) => {
          if (active) receive(update);
        },
        (reason) => {
          if (active) setTour("closed");
          report(reason);
        },
      );
    const explorer = ipc.listenForExplorer(() => void take());
    void drop.catch(report);
    void explorer
      .catch(report)
      .then(take)
      .then(() => {
        if (active) setIntakeReady(true);
      });
    return () => {
      active = false;
      for (const listener of [drop, explorer])
        void listener.then(
          (remove) => remove(),
          () => {},
        );
    };
  }, [phase, receive]);

  async function closeTour() {
    setTour("closed");
    if (settings.tourDismissed) return;
    try {
      await ipc.dismissTour();
      setSettings((previous) => ({ ...previous, tourDismissed: true }));
    } catch (reason) {
      setTourError(
        `Не удалось сохранить состояние обучения. ${errorText(reason)}`,
      );
    }
  }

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
        <nav aria-label="Навигация">
          {pages.map((item) => (
            <button
              key={item.id}
              aria-current={visiblePage === item.id ? "page" : undefined}
              data-tour-target={item.id}
              onClick={() => openPage(item.id)}
            >
              <item.icon />
              {item.label}
            </button>
          ))}
        </nav>
        <div className="rail-bottom">
          <button
            data-tour-target="training"
            disabled={phase !== "ready" || !intakeReady}
            onClick={() => {
              setTourError("");
              setTour("manual");
            }}
          >
            <GraduationCap />
            Обучение
          </button>
          <button onClick={() => void switchTheme()}>
            {dark ? <Sun /> : <Moon />}
            {dark ? "Светлая тема" : "Тёмная тема"}
          </button>
        </div>
      </aside>
      <div className="workspace">
        <header className="topbar">
          <div className="brand">
            <span>
              <FileStack size={17} aria-hidden="true" />
            </span>
            FileForge
          </div>
          <ChevronRight size={14} />
          {tourOpen ? pages[0].label : current.label}
        </header>
        <main id="workspace-main" data-page={visiblePage} tabIndex={-1}>
          <h1>{tourOpen ? pages[0].title : current.title}</h1>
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
          {tourError && (
            <p role="alert" className="notice">
              {tourError}
            </p>
          )}
          {phase === "ready" && (
            <>
              {fileError && (
                <p role="alert" className="notice">
                  {fileError}
                </p>
              )}
              {visiblePage === "home" && (
                <HomeWorkspace
                  intake={intake}
                  finishedJobs={finishedJobs}
                  imageAvailable={Boolean(imageOperation)}
                  onReceive={receive}
                  onOpenFiles={openFiles}
                  onOpenPage={openPage}
                />
              )}
              {imageOperation && imageOpened && (
                <WorkspacePanel visible={visiblePage === "image"}>
                  <Converter
                    operation={imageOperation}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                    incoming={images}
                    visible={visiblePage === "image"}
                  />
                </WorkspacePanel>
              )}
              {page === "queue" && (
                <div hidden={tourOpen}>
                  {snapshot.historyError && (
                    <p role="alert" className="notice">
                      {snapshot.historyError.message}
                    </p>
                  )}
                  <Jobs jobs={[...snapshot.jobs].reverse()} />
                </div>
              )}
              {pdfOpened && (
                <WorkspacePanel visible={visiblePage === "pdf"}>
                  <PdfWorkspace
                    key={pdfFiles?.[0]?.id}
                    incoming={pdfFiles}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </WorkspacePanel>
              )}
              {documentsOpened && (
                <WorkspacePanel visible={visiblePage === "documents"}>
                  <DocumentWorkspace
                    key={documentFiles?.[0]?.id}
                    incoming={documentFiles}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </WorkspacePanel>
              )}
              {mediaOpened && (
                <WorkspacePanel visible={visiblePage === "media"}>
                  <MediaWorkspace
                    key={mediaFile?.id}
                    incoming={mediaFile}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </WorkspacePanel>
              )}
              {archiveOpened && (
                <WorkspacePanel visible={visiblePage === "archive"}>
                  <ArchiveWorkspace
                    key={incoming.archive?.[0]?.id}
                    incoming={incoming.archive?.[0]}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </WorkspacePanel>
              )}
              {dataOpened && (
                <WorkspacePanel visible={visiblePage === "data"}>
                  <DataWorkspace
                    key={dataFile?.id}
                    incoming={dataFile}
                    directions={dataDirections}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </WorkspacePanel>
              )}
              {automationOpened && (
                <WorkspacePanel visible={visiblePage === "automation"}>
                  <AutomationWorkspace
                    directions={dataDirections}
                    directory={settings.directory}
                    updateSettings={setSettings}
                    onSubmit={() => setPage("queue")}
                  />
                </WorkspacePanel>
              )}
              {page === "history" && (
                <div hidden={tourOpen}>
                  <HistoryPage onRepeat={() => setPage("queue")} />
                </div>
              )}
              {page === "settings" && (
                <WorkspacePanel visible={visiblePage === "settings"}>
                  <SettingsPage settings={settings} update={setSettings} />
                </WorkspacePanel>
              )}
            </>
          )}
        </main>
      </div>
      {tourOpen && <AppTour onClose={() => void closeTour()} />}
    </div>
  );
}
