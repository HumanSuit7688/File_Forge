import { useEffect, useMemo, useState } from "react";
import { FolderOpen, ImagePlus, X } from "lucide-react";
import { Button } from "./components/ui/button";
import { Card } from "./components/ui/card";
import { ipc } from "./lib/ipc";
import { errorText } from "./lib/use-workspace";
import type {
  BatchRequest,
  Format,
  ImageOptions,
  Operation,
  Preview,
  SelectedFile,
  SelectionUpdate,
  Settings,
} from "./types";

const labels: Record<Format, string> = {
  png: "PNG",
  jpeg: "JPEG",
  webp: "WebP",
};

interface Props {
  operation: Operation;
  directory: string | null;
  updateSettings: (settings: Settings) => void;
  onSubmit: () => void;
  onDrop: () => void;
}

export function Converter({
  operation,
  directory,
  updateSettings,
  onSubmit,
  onDrop,
}: Props) {
  const [files, setFiles] = useState<SelectedFile[]>([]);
  const [target, setTarget] = useState<Format>("jpeg");
  const [quality, setQuality] = useState(90);
  const [background, setBackground] = useState("#ffffff");
  const [conflict, setConflict] = useState<ImageOptions["conflict"]>("suffix");
  const [savedDirectory, setSavedDirectory] = useState(Boolean(directory));
  const [action, setAction] = useState<"files" | "directory" | "submit" | null>(
    null,
  );
  const [message, setMessage] = useState("");
  const [limit, setLimit] = useState(false);
  const [result, setResult] = useState<{
    request: BatchRequest;
    directory: string | null;
    preview?: Preview;
    error?: string;
  }>();
  const request = useMemo<BatchRequest>(
    () => ({
      operationId: operation.id,
      inputs: files.map((file) => file.id),
      useSavedDirectory: savedDirectory,
      options: {
        target,
        quality,
        conflict,
        background: [
          parseInt(background.slice(1, 3), 16),
          parseInt(background.slice(3, 5), 16),
          parseInt(background.slice(5, 7), 16),
        ],
      },
    }),
    [
      operation.id,
      files,
      savedDirectory,
      target,
      quality,
      conflict,
      background,
    ],
  );
  const current =
    result?.request === request && result.directory === directory
      ? result
      : undefined;
  const preview = current?.preview;
  const previewError = current?.error;

  function addFiles(update: SelectionUpdate) {
    setLimit(update.truncated);
    setMessage("");
    setFiles((previous) => {
      const paths = new Map(previous.map((file) => [file.path, file]));
      for (const file of update.files) paths.set(file.path, file);
      return [...paths.values()].slice(0, 100);
    });
  }

  useEffect(() => {
    let active = true;
    const listener = ipc.listenForFiles((update) => {
      if (active) {
        addFiles(update);
        onDrop();
      }
    });
    void listener.catch((error) => {
      if (active) setMessage(errorText(error));
    });
    return () => {
      active = false;
      void listener.then(
        (stop) => stop(),
        () => {},
      );
    };
  }, [onDrop]);

  useEffect(() => {
    let active = true;
    async function receive() {
      if (!active) return;
      try {
        const update = await ipc.takeExplorerInputs();
        if (active && (update.files.length > 0 || update.truncated)) {
          addFiles(update);
          onDrop();
        }
      } catch (error) {
        if (active) setMessage(errorText(error));
      }
    }
    const listener = ipc.listenForExplorer(() => void receive());
    void listener.then(receive, (error) => {
      if (active) setMessage(errorText(error));
    });
    return () => {
      active = false;
      void listener.then(
        (stop) => stop(),
        () => {},
      );
    };
  }, [onDrop]);

  useEffect(() => {
    if (!request.inputs.length) return;
    let active = true;
    const timer = setTimeout(() => {
      void ipc.preview(request).then(
        (preview) => {
          if (active) setResult({ request, directory, preview });
        },
        (error) => {
          if (active)
            setResult({ request, directory, error: errorText(error) });
        },
      );
    }, 160);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [request, directory]);

  async function act(
    kind: "files" | "directory" | "submit",
    perform: () => Promise<void>,
  ) {
    setAction(kind);
    setMessage("");
    try {
      await perform();
    } catch (error) {
      setMessage(errorText(error));
    } finally {
      setAction(null);
    }
  }

  return (
    <div className="converter">
      <Card className="dropzone">
        <span className="empty-icon">
          <ImagePlus size={26} />
        </span>
        <h2>Добавьте изображения</h2>
        <p>Перетащите PNG, JPEG или WebP в окно приложения.</p>
        <Button
          disabled={action !== null}
          onClick={() =>
            void act("files", async () => {
              const selected = await ipc.chooseInputs();
              if (selected) addFiles(selected);
            })
          }
        >
          Выбрать файлы
        </Button>
      </Card>
      {message && (
        <p role="alert" className="notice">
          {message}
        </p>
      )}
      {(limit || files.length === 100) && (
        <p role="status" className="muted">
          В пакет можно добавить до 100 файлов.
        </p>
      )}
      {files.length > 0 && (
        <>
          <Card className="settings-card">
            <h2>Параметры сохранения</h2>
            <div className="form-grid">
              <label>
                Формат
                <select
                  value={target}
                  onChange={(event) => setTarget(event.target.value as Format)}
                >
                  {operation.targets.map((format) => (
                    <option key={format} value={format}>
                      {labels[format]}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                Если имя занято
                <select
                  value={conflict}
                  onChange={(event) =>
                    setConflict(event.target.value as ImageOptions["conflict"])
                  }
                >
                  <option value="suffix">Добавить суффикс</option>
                  <option value="skip">Пропустить файл</option>
                </select>
              </label>
              {target === "jpeg" && (
                <>
                  <label>
                    Качество JPEG <output>{quality}</output>
                    <input
                      type="range"
                      min="1"
                      max="100"
                      value={quality}
                      onChange={(event) =>
                        setQuality(Number(event.target.value))
                      }
                    />
                  </label>
                  <label>
                    Фон прозрачности
                    <input
                      type="color"
                      value={background}
                      onChange={(event) => setBackground(event.target.value)}
                    />
                  </label>
                </>
              )}
            </div>
            {target === "webp" && (
              <p className="muted">
                WebP сохраняется в режиме сжатия без потерь.
              </p>
            )}
            <div className="destination">
              <label>
                Папка результата
                <select
                  value={savedDirectory ? "chosen" : "source"}
                  onChange={(event) =>
                    setSavedDirectory(event.target.value === "chosen")
                  }
                >
                  <option value="source">Рядом с исходными файлами</option>
                  {directory && <option value="chosen">Выбранная папка</option>}
                </select>
              </label>
              <Button
                variant="outline"
                disabled={action !== null}
                onClick={() =>
                  void act("directory", async () => {
                    const updated = await ipc.chooseDirectory();
                    if (updated) {
                      updateSettings(updated);
                      setSavedDirectory(true);
                    }
                  })
                }
              >
                <FolderOpen size={16} /> Выбрать папку
              </Button>
            </div>
            {savedDirectory && directory && (
              <p className="path" title={directory}>
                {directory}
              </p>
            )}
          </Card>
          <section aria-labelledby="preview-heading">
            <div className="section-head">
              <h2 id="preview-heading">Предпросмотр · {files.length}</h2>
              <button
                className="text-button"
                onClick={() => {
                  setFiles([]);
                  setLimit(false);
                }}
              >
                Очистить список
              </button>
            </div>
            <Card>
              <p role="status" className="preview-summary">
                {previewError ??
                  (preview
                    ? `К обработке: ${preview.compatible - preview.skipped} · Пропуск по имени: ${preview.skipped} · Исключено: ${files.length - preview.compatible}`
                    : "Проверяем файлы и рассчитываем имена…")}
              </p>
              {preview && preview.compatible > preview.skipped && (
                <p className="preview-note">
                  Исходные метаданные не переносятся в результат.
                </p>
              )}
              <ul className="rows">
                {files.map((file) => {
                  const entry = preview?.entries.find(
                    (item) => item.id === file.id,
                  );
                  return (
                    <li key={file.id}>
                      <div className="job-name">
                        <strong title={file.path}>{file.name}</strong>
                        {entry?.error && (
                          <p className="problem">{entry.error.message}</p>
                        )}
                        {entry?.outputPath && (
                          <p className="path" title={entry.outputPath}>
                            {entry.skip ? "Имя занято · " : ""}
                            {entry.outputPath}
                          </p>
                        )}
                        {entry?.alphaToBackground && !entry.skip && (
                          <small>
                            Прозрачность заменится фоном{" "}
                            {background.toUpperCase()}
                          </small>
                        )}
                        {entry?.reduceDepth && !entry.skip && (
                          <small>
                            Глубина цвета уменьшится до 8 бит на канал.
                          </small>
                        )}
                      </div>
                      <button
                        className="icon-button"
                        aria-label={`Убрать ${file.name}`}
                        onClick={() => {
                          setFiles(files.filter((item) => item.id !== file.id));
                          setLimit(false);
                        }}
                      >
                        <X size={18} />
                      </button>
                    </li>
                  );
                })}
              </ul>
            </Card>
            <div className="convert-footer">
              <Button
                disabled={
                  !preview || preview.compatible === 0 || action !== null
                }
                onClick={() =>
                  void act("submit", async () => {
                    await ipc.submit(request);
                    setResult(undefined);
                    setFiles((current) =>
                      current.filter(
                        (file) => !request.inputs.includes(file.id),
                      ),
                    );
                    setLimit(false);
                    onSubmit();
                  })
                }
              >
                {action === "submit"
                  ? "Добавляем в очередь…"
                  : "Запустить конвертацию"}
              </Button>
            </div>
          </section>
        </>
      )}
    </div>
  );
}
