import { useState } from "react";
import { Archive, FolderOpen, X } from "lucide-react";
import { Button } from "../components/ui/button";
import { Card } from "../components/ui/card";
import { ipc } from "../lib/ipc";
import { errorText } from "../lib/use-workspace";
import type {
  ArchiveAction,
  ArchiveFormat,
  SelectedFile,
  Settings,
} from "../types";

const formats = {
  zip: "ZIP",
  sevenz: "7z",
  tar: "TAR",
  targz: "TAR.GZ",
} satisfies Record<ArchiveFormat, string>;

interface Props {
  incoming?: SelectedFile;
  directory: string | null;
  updateSettings: (settings: Settings) => void;
  onSubmit: () => void;
}

export function ArchiveWorkspace({
  incoming,
  directory,
  updateSettings,
  onSubmit,
}: Props) {
  const [mode, setMode] = useState<ArchiveAction["kind"]>(
    incoming ? "extract" : "create",
  );
  const [format, setFormat] = useState<ArchiveFormat>("zip");
  const [files, setFiles] = useState<SelectedFile[]>(
    incoming ? [incoming] : [],
  );
  const [saved, setSaved] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function act(work: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await work();
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="converter">
      {error && (
        <p role="alert" className="notice">
          {error}
        </p>
      )}
      <Card className="settings-card">
        <label className="pdf-select">
          Операция с архивом
          <select
            value={mode}
            disabled={busy}
            onChange={(event) => {
              const next =
                event.target.value === "extract" ? "extract" : "create";
              setMode(next);
              setFiles([]);
              setError("");
            }}
          >
            <option value="create">Создать архив</option>
            <option value="extract">Распаковать архив</option>
          </select>
        </label>
        {mode === "create" && (
          <label className="pdf-select">
            Формат архива
            <select
              value={format}
              disabled={busy}
              onChange={(event) =>
                setFormat(event.target.value as ArchiveFormat)
              }
            >
              {Object.entries(formats).map(([id, label]) => (
                <option key={id} value={id}>
                  {label}
                </option>
              ))}
            </select>
          </label>
        )}
        <p className="muted">
          {mode === "create"
            ? "До 100 файлов общим объёмом до 256 МиБ."
            : "ZIP, 7z, TAR и TAR.GZ распаковываются в отдельную папку."}
        </p>
        <div className="engine-actions">
          <Button
            variant="outline"
            disabled={busy}
            onClick={() =>
              void act(async () => {
                const picked = await ipc.chooseAnyFiles();
                if (!picked?.files.length) return;
                if (mode === "extract") {
                  if (
                    picked.files.length !== 1 ||
                    picked.files[0].category !== "archive"
                  )
                    throw new Error(
                      "Выберите один архив ZIP, 7z, TAR или TAR.GZ.",
                    );
                  setFiles(picked.files);
                  return;
                }
                const unique = [
                  ...new Map(
                    [...files, ...picked.files].map((file) => [
                      file.path,
                      file,
                    ]),
                  ).values(),
                ];
                if (picked.truncated || unique.length > 100)
                  throw new Error("В один архив можно добавить до 100 файлов.");
                setFiles(unique);
              })
            }
          >
            <Archive size={16} />{" "}
            {mode === "create" ? "Добавить файлы" : "Выбрать архив"}
          </Button>
        </div>
        {files.length > 0 && (
          <ul className="rows">
            {files.map((file) => (
              <li key={file.id}>
                <div className="job-name">
                  <strong>{file.name}</strong>
                  <small>{file.path}</small>
                </div>
                <Button
                  variant="outline"
                  disabled={busy}
                  aria-label={`Убрать ${file.name}`}
                  onClick={() =>
                    setFiles(files.filter((item) => item.id !== file.id))
                  }
                >
                  <X size={16} />
                </Button>
              </li>
            ))}
          </ul>
        )}
        <div className="destination">
          <label>
            Папка результата
            <select
              value={saved && directory ? "saved" : "source"}
              disabled={busy}
              onChange={(event) => setSaved(event.target.value === "saved")}
            >
              <option value="source">Рядом с первым исходным файлом</option>
              {directory && <option value="saved">Выбранная папка</option>}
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
            <FolderOpen size={16} /> Выбрать папку
          </Button>
        </div>
        {saved && directory && <p className="path">{directory}</p>}
      </Card>
      <div className="convert-footer">
        <Button
          disabled={busy || files.length === 0}
          onClick={() =>
            void act(async () => {
              await ipc.submitArchive({
                inputs: files.map((file) => file.id),
                action:
                  mode === "create" ? { kind: mode, format } : { kind: mode },
                useSavedDirectory: Boolean(saved && directory),
              });
              onSubmit();
            })
          }
        >
          {mode === "create" ? "Создать архив" : "Распаковать"}
        </Button>
      </div>
    </div>
  );
}
