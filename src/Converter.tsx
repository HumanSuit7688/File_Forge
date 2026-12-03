import { useEffect, useMemo, useState } from "react";
import { FileImage, FolderOpen, ImagePlus, Play, Plus, X } from "lucide-react";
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
  incoming?: SelectionUpdate;
  visible: boolean;
}

export function Converter({
  operation,
  directory,
  updateSettings,
  onSubmit,
  incoming,
  visible,
}: Props) {
  const [files, setFiles] = useState<SelectedFile[]>(incoming?.files ?? []);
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
  const [selectedId, setSelectedId] = useState<number>();
  const [thumbnail, setThumbnail] = useState<{
    id: number;
    png?: string;
    error?: string;
  }>();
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
  const selected = files.find((file) => file.id === selectedId) ?? files[0];
  const activeId = selected?.id;
  const activeEntry = preview?.entries.find((entry) => entry.id === activeId);
  const activeThumbnail = thumbnail?.id === activeId ? thumbnail : undefined;

  function addFiles(update: SelectionUpdate) {
    setLimit(update.truncated);
    setMessage("");
    setFiles((previous) => {
      const paths = new Map(previous.map((file) => [file.path, file]));
      for (const file of update.files) paths.set(file.path, file);
      return [...paths.values()].slice(0, 100);
    });
  }

  const [received, setReceived] = useState(incoming);
  if (incoming !== received) {
    setReceived(incoming);
    if (incoming) addFiles(incoming);
  }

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

  useEffect(() => {
    if (!visible || activeId === undefined) return;
    let active = true;
    const timer = setTimeout(() => {
      void ipc.imageThumbnail(activeId).then(
        (png) => {
          if (active) setThumbnail({ id: activeId, png });
        },
        (error) => {
          if (active) setThumbnail({ id: activeId, error: errorText(error) });
        },
      );
    }, 160);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [activeId, visible]);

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

  function chooseInputs() {
    return act("files", async () => {
      const picked = await ipc.chooseInputs();
      if (picked) addFiles(picked);
    });
  }

  return (
    <div className="converter">
      {!selected && (
        <div className="home-dropzone">
          <ImagePlus size={42} strokeWidth={1.7} aria-hidden="true" />
          <h2>Добавьте изображения</h2>
          <p className="muted">Перетащите сюда PNG, JPEG или WebP.</p>
          <Button
            disabled={action !== null}
            onClick={() => void chooseInputs()}
          >
            Выбрать файлы
          </Button>
        </div>
      )}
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
      {selected && (
        <div className="perron-grid image-grid">
          <section
            className="image-files"
            aria-labelledby="image-files-heading"
          >
            <div className="image-toolbar">
              <Button
                className="accent-outline"
                variant="outline"
                disabled={action !== null}
                onClick={() => void chooseInputs()}
              >
                <Plus size={17} aria-hidden="true" /> Добавить файлы
              </Button>
              <button
                className="text-button"
                disabled={action !== null}
                onClick={() => {
                  setFiles([]);
                  setLimit(false);
                }}
              >
                Очистить список
              </button>
            </div>
            <Card>
              <div className="image-list-head">
                <h2 id="image-files-heading">Исходные файлы</h2>
                <span>{files.length}</span>
              </div>
              <ul className="rows image-rows">
                {files.map((file) => {
                  const entry = preview?.entries.find(
                    (item) => item.id === file.id,
                  );
                  return (
                    <li key={file.id}>
                      <button
                        className="file-choice"
                        aria-pressed={activeId === file.id}
                        onClick={() => setSelectedId(file.id)}
                      >
                        <span className="image-row-icon">
                          {file.id === activeId && activeThumbnail?.png ? (
                            <img
                              alt=""
                              src={`data:image/png;base64,${activeThumbnail.png}`}
                            />
                          ) : (
                            <FileImage size={22} aria-hidden="true" />
                          )}
                        </span>
                        <span className="job-name">
                          <strong title={file.path}>{file.name}</strong>
                          {entry?.error && (
                            <span className="problem">
                              {entry.error.message}
                            </span>
                          )}
                          {entry?.outputPath && (
                            <span className="path" title={entry.outputPath}>
                              {entry.skip ? "Имя занято · " : "→ "}
                              {entry.outputPath}
                            </span>
                          )}
                          {entry?.alphaToBackground && !entry.skip && (
                            <small>
                              Фон прозрачности {background.toUpperCase()}
                            </small>
                          )}
                          {entry?.reduceDepth && !entry.skip && (
                            <small>
                              Глубина цвета уменьшится до 8 бит на канал.
                            </small>
                          )}
                        </span>
                      </button>
                      <button
                        className="icon-button"
                        aria-label={`Убрать ${file.name}`}
                        disabled={action !== null}
                        onClick={() => {
                          setFiles((previous) =>
                            previous.filter((item) => item.id !== file.id),
                          );
                          setLimit(false);
                        }}
                      >
                        <X size={17} aria-hidden="true" />
                      </button>
                    </li>
                  );
                })}
              </ul>
            </Card>
          </section>
          <Card className="settings-card image-inspector">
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
              {target === "jpeg" && (
                <label>
                  <span className="quality-label">
                    Качество JPEG <output>{quality}%</output>
                  </span>
                  <input
                    type="range"
                    min="1"
                    max="100"
                    value={quality}
                    onChange={(event) => setQuality(Number(event.target.value))}
                  />
                </label>
              )}
            </div>
            {target === "webp" && (
              <p className="muted">
                WebP сохраняется в режиме сжатия без потерь.
              </p>
            )}
            <details className="image-options">
              <summary>
                {target === "jpeg" ? "Папка, фон и имена" : "Папка и имена"}
              </summary>
              <div className="form-grid">
                <label>
                  Если имя занято
                  <select
                    value={conflict}
                    onChange={(event) =>
                      setConflict(
                        event.target.value as ImageOptions["conflict"],
                      )
                    }
                  >
                    <option value="suffix">Добавить суффикс</option>
                    <option value="skip">Пропустить файл</option>
                  </select>
                </label>
                {target === "jpeg" && (
                  <label>
                    Фон прозрачности
                    <input
                      type="color"
                      value={background}
                      onChange={(event) => setBackground(event.target.value)}
                    />
                  </label>
                )}
              </div>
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
                    {directory && (
                      <option value="chosen">Выбранная папка</option>
                    )}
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
            </details>
            <section aria-labelledby="preview-heading">
              <h2 id="preview-heading">Предпросмотр</h2>
              <div className="image-preview">
                {activeThumbnail?.png ? (
                  <img
                    alt={`Эскиз ${selected.name}`}
                    src={`data:image/png;base64,${activeThumbnail.png}`}
                    style={
                      activeEntry?.alphaToBackground
                        ? { background }
                        : undefined
                    }
                  />
                ) : (
                  <div className="image-preview-empty">
                    <FileImage size={24} aria-hidden="true" />
                    <p>{activeThumbnail?.error ?? "Загружаем эскиз…"}</p>
                  </div>
                )}
              </div>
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
                  <Play size={16} aria-hidden="true" />
                  {action === "submit"
                    ? "Добавляем в очередь…"
                    : "Запустить конвертацию"}
                </Button>
              </div>
            </section>
          </Card>
        </div>
      )}
    </div>
  );
}
