import { useState } from "react";
import { Braces, FolderOpen } from "lucide-react";
import { Button } from "../components/ui/button";
import { Card } from "../components/ui/card";
import { ipc } from "../lib/ipc";
import { errorText } from "../lib/use-workspace";
import type {
  DataDirection,
  Delimiter,
  SelectedFile,
  Settings,
} from "../types";

interface Props {
  incoming?: SelectedFile;
  directions: DataDirection[];
  directory: string | null;
  updateSettings: (settings: Settings) => void;
  onSubmit: () => void;
}

const guides: Record<string, string> = {
  "data.csv-to-json":
    "Первая строка задаёт уникальные имена столбцов. Все ячейки, включая пустые, сохраняются как текст.",
  "data.json-to-csv":
    "Нужен массив объектов с одинаковыми полями. Столбцы идут по алфавиту, null даёт пустую ячейку. Текст, похожий на формулу, блокируется.",
  "data.json-to-yaml":
    "Сохраняются значения и вложенность. Форматирование и порядок ключей могут измениться.",
  "data.yaml-to-json":
    "Обрабатывается один документ со строковыми ключами. Комментарии опускаются. Якоря, ссылки и пользовательские теги не поддерживаются.",
};

export function DataWorkspace({
  incoming,
  directions,
  directory,
  updateSettings,
  onSubmit,
}: Props) {
  const [file, setFile] = useState<SelectedFile | undefined>(incoming);
  const [selected, setSelected] = useState("");
  const [sheet, setSheet] = useState(1);
  const [delimiter, setDelimiter] = useState<Delimiter>("semicolon");
  const [useDirectory, setUseDirectory] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const extension = file?.name.split(".").at(-1)?.toLowerCase();
  const options = directions.filter(
    (item) => item.input === (extension === "yml" ? "yaml" : extension),
  );
  const direction = options.find((item) => item.id === selected) ?? options[0];
  const workbook =
    direction && ["xls", "xlsx", "ods"].includes(direction.input);
  const csv = direction?.input === "csv" || direction?.output === "csv";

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
      <Card className="empty">
        <span className="empty-icon">
          <Braces size={26} />
        </span>
        {file ? (
          <h2 title={file.path}>{file.name}</h2>
        ) : (
          <p>XLS, XLSX, ODS, CSV, JSON и YAML</p>
        )}
        <Button
          disabled={busy}
          onClick={() =>
            void act(async () => {
              const picked = (await ipc.chooseData())?.files[0];
              if (picked) setFile(picked);
            })
          }
        >
          {file ? "Выбрать другой файл" : "Выбрать файл данных"}
        </Button>
      </Card>
      {file && (
        <>
          <Card className="settings-card">
            <label className="pdf-select">
              Направление
              <select
                value={direction?.id ?? ""}
                disabled={busy || !direction}
                onChange={(event) => setSelected(event.target.value)}
              >
                {!direction && (
                  <option value="">Неподдерживаемый формат</option>
                )}
                {options.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.title}
                  </option>
                ))}
              </select>
            </label>
            {csv && (
              <label className="pdf-select">
                Разделитель CSV
                <select
                  value={delimiter}
                  disabled={busy}
                  onChange={(event) =>
                    setDelimiter(event.target.value as Delimiter)
                  }
                >
                  <option value="semicolon">Точка с запятой (;)</option>
                  <option value="comma">Запятая (,)</option>
                  <option value="tab">Табуляция</option>
                </select>
              </label>
            )}
            {workbook && (
              <label className="pdf-select">
                Номер листа в книге
                <input
                  type="number"
                  min={1}
                  max={65535}
                  value={sheet}
                  disabled={busy}
                  onChange={(event) => setSheet(Number(event.target.value))}
                />
              </label>
            )}
            {direction && (
              <p className="muted">
                {workbook
                  ? "CSV содержит значения одного листа. Формулы, оформление и другие листы теряются."
                  : direction.output === "xlsx"
                    ? "Каждая ячейка CSV переносится как текст, включая ведущие нули. Первая строка остаётся первой строкой листа."
                    : guides[direction.id]}
              </p>
            )}
            <div className="destination">
              <label>
                Папка результата
                <select
                  value={useDirectory && directory ? "chosen" : "source"}
                  disabled={busy}
                  onChange={(event) =>
                    setUseDirectory(event.target.value === "chosen")
                  }
                >
                  <option value="source">Рядом с исходным файлом</option>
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
                      setUseDirectory(true);
                    }
                  })
                }
              >
                <FolderOpen size={16} /> Выбрать папку
              </Button>
            </div>
            {useDirectory && directory && <p className="path">{directory}</p>}
          </Card>
          <div className="convert-footer">
            <Button
              disabled={
                busy ||
                !direction ||
                Boolean(
                  workbook &&
                  (!Number.isInteger(sheet) || sheet < 1 || sheet > 65535),
                )
              }
              onClick={() =>
                void act(async () => {
                  if (!direction) return;
                  await ipc.submitData({
                    operationId: direction.id,
                    input: file.id,
                    delimiter: csv ? delimiter : null,
                    sheet: workbook ? sheet : null,
                    useSavedDirectory: Boolean(useDirectory && directory),
                  });
                  onSubmit();
                })
              }
            >
              {busy ? "Подождите…" : "Запустить преобразование"}
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
