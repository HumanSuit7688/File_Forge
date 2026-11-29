import { useEffect, useState } from "react";
import { ArrowDown, ArrowUp, FileText, FolderOpen, X } from "lucide-react";
import { Button } from "../components/ui/button";
import { Card } from "../components/ui/card";
import { ipc } from "../lib/ipc";
import { errorText } from "../lib/use-workspace";
import type { SelectedFile, Settings } from "../types";
import { PageEditor, initialPages, type EditablePage } from "./PageEditor";
import { pdfIpc, type PdfAction, type PdfAvailability } from "./ipc";

const operations = [
  { id: "merge", label: "Объединить PDF", engine: "qpdf" },
  {
    id: "organize",
    label: "Изменить порядок, удалить или повернуть страницы",
    engine: "qpdf",
  },
  { id: "extract", label: "Извлечь отдельные страницы", engine: "qpdf" },
  { id: "split", label: "Разделить PDF", engine: "qpdf" },
  { id: "compress", label: "Сжать PDF без потери качества", engine: "qpdf" },
  {
    id: "raster",
    label: "Сохранить страницы в PNG или JPEG",
    engine: "pdfium",
  },
  { id: "text", label: "Извлечь текст", engine: "pdfium" },
  { id: "create", label: "Создать PDF из изображений", engine: null },
] as const;

interface Props {
  incoming?: SelectedFile[];
  directory: string | null;
  updateSettings: (settings: Settings) => void;
  onSubmit: () => void;
}

export function PdfWorkspace({
  incoming,
  directory,
  updateSettings,
  onSubmit,
}: Props) {
  const [mode, setMode] = useState<PdfAction["kind"]>(
    incoming?.length === 1 ? "compress" : "merge",
  );
  const [files, setFiles] = useState<SelectedFile[]>(
    incoming?.slice(0, 32) ?? [],
  );
  const [availability, setAvailability] = useState<PdfAvailability>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [metadata, setMetadata] = useState<{
    id: number;
    count?: number;
    error?: string;
  }>();
  const [pages, setPages] = useState<EditablePage[]>([]);
  const [pagesPerFile, setPagesPerFile] = useState(1);
  const [first, setFirst] = useState(1);
  const [last, setLast] = useState<number>();
  const [format, setFormat] = useState<"png" | "jpeg">("png");
  const [pixels, setPixels] = useState(1600);
  const [paper, setPaper] = useState<"a4" | "letter">("a4");
  const [margin, setMargin] = useState(10);
  const [saved, setSaved] = useState(Boolean(directory));

  const current = operations.find((operation) => operation.id === mode)!;
  const create = mode === "create";
  const many = create || mode === "merge";
  const primary = files[0]?.id;
  const metadataId = !many ? primary : undefined;
  const pageCount =
    metadata && metadata.id === primary ? metadata.count : undefined;
  const docFailure =
    metadata && metadata.id === primary ? metadata.error : undefined;
  const engineMissing =
    current.engine && availability && !availability[current.engine];
  const end = last ?? Math.min(pageCount ?? 1, 100);
  const selected = pages.filter((item) => item.included);

  useEffect(() => {
    let active = true;
    void pdfIpc.availability().then(
      (result) => {
        if (active) setAvailability(result);
      },
      (error) => {
        if (active) setError(errorText(error));
      },
    );
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    if (metadataId === undefined || !availability || engineMissing) return;
    let active = true;
    void pdfIpc.metadata(metadataId).then(
      (count) => {
        if (active) {
          setMetadata({ id: metadataId, count });
          setPages(initialPages(count));
          setLast(undefined);
        }
      },
      (error) => {
        if (active) setMetadata({ id: metadataId, error: errorText(error) });
      },
    );
    return () => {
      active = false;
    };
  }, [availability, engineMissing, metadataId]);

  async function act(fn: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await fn();
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(false);
    }
  }

  function move(from: number, by: number) {
    const to = from + by;
    if (to < 0 || to >= files.length) return;
    const list = [...files];
    [list[to], list[from]] = [list[from], list[to]];
    setFiles(list);
  }

  function action(): PdfAction {
    switch (mode) {
      case "organize":
      case "extract":
        return {
          kind: mode,
          pages: selected.map(({ page, rotation }) => ({ page, rotation })),
        };
      case "split":
        return { kind: mode, pagesPerFile };
      case "raster":
        return { kind: mode, first, last: end, format, pixels };
      case "create":
        return { kind: mode, paper, marginMm: margin };
      default:
        return { kind: mode };
    }
  }

  const valid =
    files.length >= (mode === "merge" ? 2 : 1) &&
    (many || Boolean(pageCount)) &&
    ((mode !== "organize" && mode !== "extract") || selected.length > 0) &&
    (mode !== "raster" ||
      (first >= 1 &&
        end >= first &&
        end - first < 100 &&
        end <= (pageCount ?? 0))) &&
    (mode !== "split" ||
      (pagesPerFile >= 1 &&
        pagesPerFile <= (pageCount ?? 0) &&
        Math.ceil((pageCount ?? 0) / pagesPerFile) <= 100)) &&
    (!create || (margin >= 0 && margin <= 40));

  return (
    <div className="converter">
      <Card className="settings-card">
        <label className="pdf-select">
          Операция
          <select
            value={mode}
            disabled={busy}
            onChange={(event) => {
              const next = event.target.value as PdfAction["kind"];
              if (create !== (next === "create")) setFiles([]);
              else if (next !== "create" && next !== "merge")
                setFiles(files.slice(0, 1));
              setMode(next);
              setError("");
            }}
          >
            {operations.map((item) => (
              <option key={item.id} value={item.id}>
                {item.label}
              </option>
            ))}
          </select>
        </label>
        {engineMissing && (
          <p role="status" className="problem">
            Для этой операции нужен{" "}
            {current.engine === "qpdf" ? "qpdf" : "PDFium"}. Установите сборку
            FileForge с PDF-компонентами.
          </p>
        )}
        <Button
          className="justify-self-start"
          disabled={busy || Boolean(engineMissing)}
          onClick={() =>
            void act(async () => {
              const choice = await (create
                ? ipc.chooseInputs()
                : pdfIpc.pick());
              if (!choice?.files.length) return;
              if (!many && choice.files.length > 1) {
                setError("Для этой операции выберите один PDF.");
                return;
              }
              const unique = new Map(
                (many ? files : []).map((file) => [file.path, file]),
              );
              for (const file of choice.files) unique.set(file.path, file);
              if (unique.size > 32 || choice.truncated)
                setError("За один раз можно обработать до 32 файлов.");
              setFiles([...unique.values()].slice(0, 32));
            })
          }
        >
          <FileText size={17} />
          {create ? "Выбрать изображения" : "Выбрать PDF"}
        </Button>
        {files.length > 0 && (
          <ol className="rows pdf-inputs">
            {files.map((file, i) => (
              <li key={file.id}>
                <div className="job-name">
                  <strong title={file.path}>{file.name}</strong>
                </div>
                {many && (
                  <>
                    <button
                      className="icon-button"
                      aria-label={`Поднять ${file.name}`}
                      disabled={busy || i === 0}
                      onClick={() => move(i, -1)}
                    >
                      <ArrowUp size={17} />
                    </button>
                    <button
                      className="icon-button"
                      aria-label={`Опустить ${file.name}`}
                      disabled={busy || i === files.length - 1}
                      onClick={() => move(i, 1)}
                    >
                      <ArrowDown size={17} />
                    </button>
                  </>
                )}
                <button
                  className="icon-button"
                  disabled={busy}
                  aria-label={`Убрать ${file.name}`}
                  onClick={() =>
                    setFiles(files.filter((item) => item.id !== file.id))
                  }
                >
                  <X size={17} />
                </button>
              </li>
            ))}
          </ol>
        )}
        {metadataId !== undefined && !engineMissing && (
          <p className={docFailure ? "problem" : "muted"} role="status">
            {docFailure ??
              (pageCount ? `Страниц в PDF: ${pageCount}` : "Читаем документ…")}
          </p>
        )}
      </Card>
      {error && (
        <p className="notice" role="alert">
          {error}
        </p>
      )}
      {(mode === "organize" || mode === "extract") &&
        primary !== undefined &&
        pageCount &&
        pages.length > 0 && (
          <PageEditor
            key={primary}
            fileId={primary}
            pages={pages}
            edit={setPages}
            thumbnails={Boolean(availability?.pdfium)}
          />
        )}
      {files.length > 0 && (
        <>
          <Card className="settings-card">
            <h2>Сохранение результата</h2>
            {mode === "split" && (
              <label className="pdf-select">
                Страниц в каждой части
                <input
                  type="number"
                  min="1"
                  max={pageCount}
                  value={pagesPerFile}
                  onChange={(event) =>
                    setPagesPerFile(event.target.valueAsNumber || 0)
                  }
                />
              </label>
            )}
            {mode === "raster" && (
              <div className="form-grid pdf-fields">
                <label>
                  Первая страница
                  <input
                    type="number"
                    min="1"
                    max={pageCount}
                    value={first}
                    onChange={(event) =>
                      setFirst(event.target.valueAsNumber || 0)
                    }
                  />
                </label>
                <label>
                  Последняя страница
                  <input
                    type="number"
                    min="1"
                    max={pageCount}
                    value={end}
                    onChange={(event) =>
                      setLast(event.target.valueAsNumber || 0)
                    }
                  />
                </label>
                <label>
                  Формат изображения
                  <select
                    value={format}
                    onChange={(event) =>
                      setFormat(event.target.value as typeof format)
                    }
                  >
                    <option value="png">PNG</option>
                    <option value="jpeg">JPEG</option>
                  </select>
                </label>
                <label>
                  Длинная сторона
                  <select
                    value={pixels}
                    onChange={(event) => setPixels(Number(event.target.value))}
                  >
                    <option value={800}>800 пикселей</option>
                    <option value={1600}>1600 пикселей</option>
                    <option value={2400}>2400 пикселей</option>
                  </select>
                </label>
              </div>
            )}
            {mode === "create" && (
              <div className="form-grid pdf-fields">
                <label>
                  Размер страницы
                  <select
                    value={paper}
                    onChange={(event) =>
                      setPaper(event.target.value as typeof paper)
                    }
                  >
                    <option value="a4">A4</option>
                    <option value="letter">Letter</option>
                  </select>
                </label>
                <label>
                  Поля, мм
                  <input
                    type="number"
                    min="0"
                    max="40"
                    value={margin}
                    onChange={(event) => setMargin(Number(event.target.value))}
                  />
                </label>
              </div>
            )}
            {mode === "compress" && (
              <p className="muted">
                Размер может не уменьшиться, если документ уже оптимизирован.
              </p>
            )}
            {mode === "text" && (
              <p className="muted">
                Сохраняется текстовый слой. Страницы сканов без текстового слоя
                пропускаются.
              </p>
            )}
            {mode === "raster" && (
              <p className="muted">
                За один раз можно сохранить до 100 страниц.
              </p>
            )}
            {mode === "split" && (
              <p className="muted">За один раз можно создать до 100 частей.</p>
            )}
            {current.engine === "qpdf" && (
              <p className="muted">
                Изменение PDF может сделать электронную подпись
                недействительной. Исходный документ сохранится.
              </p>
            )}
            <div className="destination">
              <label>
                Папка результата
                <select
                  disabled={busy}
                  value={saved && directory ? "chosen" : "source"}
                  onChange={(event) =>
                    setSaved(event.target.value === "chosen")
                  }
                >
                  <option value="source">Рядом с первым исходным файлом</option>
                  {directory && <option value="chosen">Выбранная папка</option>}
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
                      setSaved(true);
                    }
                  })
                }
              >
                <FolderOpen size={16} />
                Выбрать папку
              </Button>
            </div>
            {saved && directory && (
              <p className="path" title={directory}>
                {directory}
              </p>
            )}
          </Card>
          <div className="convert-footer">
            <Button
              disabled={
                !valid ||
                busy ||
                Boolean(engineMissing) ||
                (current.engine !== null && !availability)
              }
              onClick={() =>
                void act(async () => {
                  await pdfIpc.run(
                    files.map((file) => file.id),
                    Boolean(saved && directory),
                    action(),
                  );
                  onSubmit();
                })
              }
            >
              {busy ? "Подождите…" : "Запустить операцию"}
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
