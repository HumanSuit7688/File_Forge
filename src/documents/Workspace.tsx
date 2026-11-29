import { useEffect, useState } from "react";
import {
  ArrowLeft,
  ExternalLink,
  FileText,
  FolderOpen,
  Settings2,
  X,
} from "lucide-react";
import { Button } from "../components/ui/button";
import { Card } from "../components/ui/card";
import { ipc } from "../lib/ipc";
import { errorText } from "../lib/use-workspace";
import type { SelectedFile, Settings } from "../types";
import {
  documentIpc,
  type Direction,
  type DocumentFormat,
  type EngineStatus,
} from "./ipc";

const labels: Record<DocumentFormat, string> = {
  pdf: "PDF",
  doc: "DOC",
  docx: "DOCX",
  odt: "ODT",
  rtf: "RTF",
  txt: "TXT",
  html: "HTML",
  markdown: "Markdown",
};

function sourceFormat(filename: string) {
  const extension = filename.split(".").pop()?.toLowerCase();
  if (extension === "htm") return "html";
  if (extension === "md") return "markdown";
  return extension;
}

interface Props {
  incoming?: SelectedFile[];
  directory: string | null;
  updateSettings: (settings: Settings) => void;
  onSubmit: () => void;
}

export function DocumentWorkspace({
  incoming,
  directory,
  updateSettings,
  onSubmit,
}: Props) {
  const [engines, setEngines] = useState<EngineStatus[]>([]);
  const [directions, setDirections] = useState<Direction[]>([]);
  const [files, setFiles] = useState<SelectedFile[]>(
    incoming?.slice(0, 50) ?? [],
  );
  const [target, setTarget] = useState<DocumentFormat>("pdf");
  const [useDirectory, setUseDirectory] = useState(Boolean(directory));
  const [enginesVisible, setEnginesVisible] = useState(false);
  const [busy, setBusy] = useState(false);
  const [checking, setChecking] = useState(true);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    void Promise.all([documentIpc.directions(), documentIpc.engines()])
      .then(
        ([directions, engines]) => {
          if (active) {
            setDirections(directions);
            setEngines(engines);
          }
        },
        (error) => {
          if (active) setError(errorText(error));
        },
      )
      .finally(() => {
        if (active) setChecking(false);
      });
    return () => {
      active = false;
    };
  }, []);

  const matching = directions.filter(
    (rule) =>
      !files.length ||
      files.some((file) => sourceFormat(file.name) === rule.source),
  );
  const targets = [...new Set(matching.map((rule) => rule.target))];
  const selected = targets.includes(target) ? target : targets[0];
  const rows = files.map((file) => {
    const rule = matching.find(
      (rule) =>
        rule.source === sourceFormat(file.name) && rule.target === selected,
    );
    return {
      file,
      rule,
      engine: engines.find((engine) => engine.id === rule?.engine),
    };
  });
  const ready = rows.filter(
    (row) => row.rule && row.engine?.version && !row.engine.problem,
  );

  async function act(action: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (error) {
      setError(errorText(error));
    } finally {
      setBusy(false);
    }
  }

  function updateEngine(status: EngineStatus) {
    setEngines((previous) =>
      previous.some((engine) => engine.id === status.id)
        ? previous.map((engine) => (engine.id === status.id ? status : engine))
        : [...previous, status],
    );
  }

  return (
    <div className="converter">
      <div className="section-head">
        <p className="muted">
          {enginesVisible
            ? "LibreOffice и Pandoc подключаются отдельно."
            : "Офисные документы, Markdown, HTML и TXT"}
        </p>
        <Button
          variant="outline"
          disabled={busy}
          onClick={() => {
            setError("");
            setEnginesVisible(!enginesVisible);
          }}
        >
          {enginesVisible ? <ArrowLeft size={16} /> : <Settings2 size={16} />}
          {enginesVisible ? "К документам" : "Движки"}
        </Button>
      </div>
      {error && (
        <p className="notice" role="alert">
          {error}
        </p>
      )}
      {checking && (
        <p role="status" className="muted">
          Проверяем движки…
        </p>
      )}
      {enginesVisible ? (
        <>
          {engines.map((engine) => (
            <Card key={engine.id} className="settings-card">
              <h2>{engine.name}</h2>
              <p className={engine.problem ? "problem" : "muted"}>
                {engine.problem?.message ?? engine.version}
              </p>
              <p className="muted">
                {engine.source === "manual"
                  ? "Путь выбран вручную"
                  : engine.source === "bundled"
                    ? "Установлен вместе с FileForge"
                    : engine.source === "system"
                      ? "Системная установка"
                      : "Движок не найден"}{" "}
                · {engine.license}
              </p>
              {engine.path && <p className="path">{engine.path}</p>}
              <div className="engine-actions">
                <Button
                  variant="outline"
                  disabled={busy}
                  onClick={() =>
                    void act(async () => {
                      const status = await documentIpc.enginePath(engine.id);
                      if (status) updateEngine(status);
                    })
                  }
                >
                  Указать путь
                </Button>
                {engine.source === "manual" && (
                  <Button
                    variant="outline"
                    disabled={busy}
                    onClick={() =>
                      void act(async () => {
                        updateEngine(await documentIpc.reset(engine.id));
                      })
                    }
                  >
                    Автопоиск
                  </Button>
                )}
                <Button
                  variant="outline"
                  disabled={busy}
                  onClick={() => void act(() => documentIpc.website(engine.id))}
                >
                  <ExternalLink size={16} />
                  Официальный сайт
                </Button>
              </div>
            </Card>
          ))}
          <Button
            variant="outline"
            className="justify-self-start"
            disabled={busy || checking}
            onClick={() =>
              void act(async () => {
                setEngines(await documentIpc.engines());
              })
            }
          >
            Проверить снова
          </Button>
        </>
      ) : (
        <>
          <Card className="dropzone">
            <span className="empty-icon">
              <FileText size={26} />
            </span>
            <h2>Добавьте документы</h2>
            <Button
              disabled={busy}
              onClick={() =>
                void act(async () => {
                  const selection = await documentIpc.pick();
                  if (!selection) return;
                  const paths = new Map(files.map((file) => [file.path, file]));
                  for (const file of selection.files)
                    paths.set(file.path, file);
                  if (selection.truncated || paths.size > 50)
                    setError("В пакете помещается до 50 документов.");
                  setFiles([...paths.values()].slice(0, 50));
                })
              }
            >
              Выбрать документы
            </Button>
          </Card>
          {files.length > 0 && (
            <>
              <Card className="settings-card">
                <h2>Сохранение результата</h2>
                <label className="pdf-select">
                  Формат
                  <select
                    value={selected ?? ""}
                    disabled={busy || targets.length === 0}
                    onChange={(event) =>
                      setTarget(event.target.value as DocumentFormat)
                    }
                  >
                    {targets.length === 0 && (
                      <option value="">Нет доступных направлений</option>
                    )}
                    {targets.map((format) => (
                      <option key={format} value={format}>
                        {labels[format]}
                      </option>
                    ))}
                  </select>
                </label>
                <div className="destination">
                  <label>
                    Папка результата
                    <select
                      disabled={busy}
                      value={useDirectory && directory ? "chosen" : "source"}
                      onChange={(event) =>
                        setUseDirectory(event.target.value === "chosen")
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
                    disabled={busy}
                    onClick={() =>
                      void act(async () => {
                        const settings = await ipc.chooseDirectory();
                        if (settings) {
                          updateSettings(settings);
                          setUseDirectory(true);
                        }
                      })
                    }
                  >
                    <FolderOpen size={16} />
                    Выбрать папку
                  </Button>
                </div>
                {useDirectory && directory && (
                  <p className="path">{directory}</p>
                )}
                <p className="muted">
                  При совпадении имён добавляется суффикс. Шрифты и расположение
                  элементов могут отличаться от оригинала.
                </p>
              </Card>
              <Card>
                <p className="preview-summary" role="status">
                  К обработке: {ready.length} · Исключено:{" "}
                  {rows.length - ready.length}
                </p>
                <ul className="rows">
                  {rows.map(({ file, rule, engine }) => (
                    <li key={file.id}>
                      <div className="job-name">
                        <strong title={file.path}>{file.name}</strong>
                        {!rule ? (
                          <small>
                            Формат не поддерживается для выбранного результата.
                          </small>
                        ) : (
                          <small>
                            {engine?.version ??
                              (rule.engine === "pandoc"
                                ? "Требуется Pandoc"
                                : "Требуется LibreOffice")}
                          </small>
                        )}
                      </div>
                      <button
                        className="icon-button"
                        aria-label={`Убрать ${file.name}`}
                        disabled={busy}
                        onClick={() =>
                          setFiles(files.filter((item) => item.id !== file.id))
                        }
                      >
                        <X size={16} />
                      </button>
                    </li>
                  ))}
                </ul>
              </Card>
              <div className="convert-footer">
                <Button
                  disabled={
                    busy || ready.length === 0 || selected === undefined
                  }
                  onClick={() =>
                    void act(async () => {
                      if (selected === undefined) return;
                      await documentIpc.submit(
                        ready.map(({ file }) => file.id),
                        selected,
                        Boolean(useDirectory && directory),
                      );
                      onSubmit();
                    })
                  }
                >
                  {busy ? "Подождите…" : "Запустить преобразование"}
                </Button>
              </div>
            </>
          )}
        </>
      )}
    </div>
  );
}
