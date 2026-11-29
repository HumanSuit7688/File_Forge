import { useEffect, useMemo, useState } from "react";
import { ArrowDown, ArrowUp, FolderOpen, X } from "lucide-react";
import { Button } from "../components/ui/button";
import { Card } from "../components/ui/card";
import { ipc } from "../lib/ipc";
import { errorText } from "../lib/use-workspace";
import type {
  DataDirection,
  Delimiter,
  Format,
  Preset,
  Recipe,
  RecipeStep,
  SelectedFile,
  Settings,
} from "../types";

const imageStep: RecipeStep = {
  kind: "image",
  options: {
    target: "jpeg",
    quality: 90,
    background: [255, 255, 255],
    conflict: "suffix",
  },
};
const pdfStep: RecipeStep = { kind: "pdf", paper: "a4", marginMm: 10 };

interface Props {
  directions: DataDirection[];
  directory: string | null;
  updateSettings: (value: Settings) => void;
  onSubmit: () => void;
}

function key(step: RecipeStep) {
  return step.kind === "data" ? step.operationId : step.kind;
}

function dataStep(direction: DataDirection): RecipeStep {
  return {
    kind: "data",
    operationId: direction.id,
    delimiter:
      direction.input === "csv" || direction.output === "csv"
        ? "semicolon"
        : null,
  };
}

export function AutomationWorkspace({
  directions,
  directory,
  updateSettings,
  onSubmit,
}: Props) {
  const [recipe, setRecipe] = useState<Recipe>({
    version: 1,
    steps: [imageStep],
  });
  const [presets, setPresets] = useState<Preset[]>([]);
  const [name, setName] = useState("");
  const [file, setFile] = useState<SelectedFile>();
  const [useDirectory, setUseDirectory] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [result, setResult] = useState<{
    request: object;
    directory: string | null;
    path?: string;
    error?: string;
  }>();
  const request = useMemo(
    () =>
      file && {
        input: file.id,
        useSavedDirectory: Boolean(useDirectory && directory),
        recipe,
      },
    [file, recipe, useDirectory, directory],
  );
  const preview =
    result?.request === request && result?.directory === directory
      ? result
      : undefined;

  useEffect(() => {
    let active = true;
    void ipc.presets().then(
      (items) => {
        if (active) setPresets(items);
      },
      (reason) => {
        if (active) setError(errorText(reason));
      },
    );
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    if (!request) return;
    let active = true;
    const timer = setTimeout(() => {
      void ipc.previewRecipe(request).then(
        (path) => {
          if (active) setResult({ request, directory, path });
        },
        (reason) => {
          if (active)
            setResult({ request, directory, error: errorText(reason) });
        },
      );
    }, 170);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [request, directory]);

  async function act(work: () => Promise<void>) {
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await work();
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(false);
    }
  }

  function setSteps(steps: RecipeStep[]) {
    setRecipe({ ...recipe, steps });
  }

  function edit(index: number, step: RecipeStep) {
    setSteps(
      recipe.steps.map((current, position) =>
        position === index ? step : current,
      ),
    );
  }

  function move(index: number, offset: number) {
    const steps = [...recipe.steps];
    [steps[index], steps[index + offset]] = [
      steps[index + offset],
      steps[index],
    ];
    setSteps(steps);
  }

  function append() {
    const last = recipe.steps.at(-1);
    const previous =
      last?.kind === "data"
        ? directions.find((direction) => direction.id === last.operationId)
        : undefined;
    const next =
      previous &&
      directions.find((direction) => direction.input === previous.output);
    setSteps([...recipe.steps, next ? dataStep(next) : imageStep]);
  }

  return (
    <div className="converter">
      {error && (
        <p className="notice" role="alert">
          {error}
        </p>
      )}
      {notice && (
        <p role="status" className="muted">
          {notice}
        </p>
      )}
      <Card className="settings-card">
        <h2>Пресеты</h2>
        {presets.length > 0 && (
          <ul className="rows">
            {presets.map((preset) => (
              <li key={preset.id}>
                <div className="job-name">
                  <strong>{preset.name}</strong>
                  <small>
                    {preset.recipe
                      ? `Шагов: ${preset.recipe.steps.length}`
                      : `Версия схемы ${preset.version} недоступна`}
                  </small>
                </div>
                <Button
                  variant="outline"
                  disabled={busy || !preset.recipe}
                  onClick={() => {
                    if (preset.recipe) {
                      setRecipe(preset.recipe);
                      setName("");
                      setNotice(`Загружен пресет «${preset.name}».`);
                    }
                  }}
                >
                  Загрузить
                </Button>
                <Button
                  variant="outline"
                  aria-label={`Удалить пресет «${preset.name}»`}
                  disabled={busy}
                  onClick={() =>
                    void act(async () => {
                      await ipc.removePreset(preset.id);
                      setPresets(await ipc.presets());
                    })
                  }
                >
                  Удалить
                </Button>
              </li>
            ))}
          </ul>
        )}
        <div className="destination">
          <label>
            Название пресета
            <input
              value={name}
              maxLength={60}
              onChange={(event) => setName(event.target.value)}
            />
          </label>
          <Button
            variant="outline"
            disabled={busy || !name.trim()}
            onClick={() =>
              void act(async () => {
                await ipc.savePreset(name.trim(), recipe);
                setPresets(await ipc.presets());
                setName("");
                setNotice("Пресет сохранён.");
              })
            }
          >
            Сохранить пресет
          </Button>
        </div>
      </Card>
      <Card className="settings-card">
        <h2>Шаги</h2>
        {recipe.steps.map((step, index) => (
          <fieldset className="recipe-step" key={index} disabled={busy}>
            <legend>Шаг {index + 1}</legend>
            <div className="form-grid pdf-fields">
              <label className="pdf-select">
                Операция шага {index + 1}
                <select
                  value={key(step)}
                  onChange={(event) => {
                    const value = event.target.value;
                    const direction = directions.find(
                      (item) => item.id === value,
                    );
                    edit(
                      index,
                      direction
                        ? dataStep(direction)
                        : value === "pdf"
                          ? pdfStep
                          : imageStep,
                    );
                  }}
                >
                  <option value="image">Конвертация изображения</option>
                  <option value="pdf">Изображение в PDF</option>
                  {directions.map((direction) => (
                    <option key={direction.id} value={direction.id}>
                      {direction.title}
                    </option>
                  ))}
                </select>
              </label>
              {step.kind === "image" && (
                <>
                  <label className="pdf-select">
                    Формат шага {index + 1}
                    <select
                      value={step.options.target}
                      onChange={(event) =>
                        edit(index, {
                          ...step,
                          options: {
                            ...step.options,
                            target: event.target.value as Format,
                          },
                        })
                      }
                    >
                      <option value="jpeg">JPEG</option>
                      <option value="png">PNG</option>
                      <option value="webp">WebP</option>
                    </select>
                  </label>
                  {step.options.target === "jpeg" && (
                    <>
                      <label className="pdf-select">
                        Качество JPEG
                        <input
                          type="number"
                          min={1}
                          max={100}
                          value={step.options.quality}
                          onChange={(event) =>
                            edit(index, {
                              ...step,
                              options: {
                                ...step.options,
                                quality: Number(event.target.value),
                              },
                            })
                          }
                        />
                      </label>
                      <label className="pdf-select">
                        Фон прозрачных областей
                        <input
                          type="color"
                          value={`#${step.options.background.map((value) => value.toString(16).padStart(2, "0")).join("")}`}
                          onChange={(event) =>
                            edit(index, {
                              ...step,
                              options: {
                                ...step.options,
                                background: [
                                  parseInt(event.target.value.slice(1, 3), 16),
                                  parseInt(event.target.value.slice(3, 5), 16),
                                  parseInt(event.target.value.slice(5, 7), 16),
                                ],
                              },
                            })
                          }
                        />
                      </label>
                    </>
                  )}
                </>
              )}
              {step.kind === "pdf" && (
                <>
                  <label className="pdf-select">
                    Размер страницы
                    <select
                      value={step.paper}
                      onChange={(event) =>
                        edit(index, {
                          ...step,
                          paper: event.target.value as "a4" | "letter",
                        })
                      }
                    >
                      <option value="a4">A4</option>
                      <option value="letter">Letter</option>
                    </select>
                  </label>
                  <label className="pdf-select">
                    Поля, мм
                    <input
                      type="number"
                      min={0}
                      max={40}
                      value={step.marginMm}
                      onChange={(event) =>
                        edit(index, {
                          ...step,
                          marginMm: Number(event.target.value),
                        })
                      }
                    />
                  </label>
                </>
              )}
              {step.kind === "data" && step.delimiter && (
                <label className="pdf-select">
                  Разделитель CSV
                  <select
                    value={step.delimiter}
                    onChange={(event) =>
                      edit(index, {
                        ...step,
                        delimiter: event.target.value as Delimiter,
                      })
                    }
                  >
                    <option value="semicolon">Точка с запятой (;)</option>
                    <option value="comma">Запятая (,)</option>
                    <option value="tab">Табуляция</option>
                  </select>
                </label>
              )}
            </div>
            <div className="engine-actions">
              <Button
                variant="outline"
                disabled={index === 0}
                aria-label={`Поднять шаг ${index + 1}`}
                onClick={() => move(index, -1)}
              >
                <ArrowUp size={16} />
              </Button>
              <Button
                variant="outline"
                disabled={index === recipe.steps.length - 1}
                aria-label={`Опустить шаг ${index + 1}`}
                onClick={() => move(index, 1)}
              >
                <ArrowDown size={16} />
              </Button>
              <Button
                variant="outline"
                disabled={recipe.steps.length === 1}
                aria-label={`Убрать шаг ${index + 1}`}
                onClick={() =>
                  setSteps(
                    recipe.steps.filter((_, position) => position !== index),
                  )
                }
              >
                <X size={16} />
              </Button>
            </div>
          </fieldset>
        ))}
        <Button
          variant="outline"
          disabled={busy || recipe.steps.length >= 5}
          onClick={append}
        >
          Добавить шаг
        </Button>
      </Card>
      <Card className="settings-card">
        <h2>Запуск</h2>
        {file && (
          <p className="path" title={file.path}>
            {file.name}
          </p>
        )}
        <Button
          variant="outline"
          disabled={busy}
          onClick={() =>
            void act(async () => {
              const selected = (await ipc.chooseRecipeInput())?.files[0];
              if (selected) setFile(selected);
            })
          }
        >
          {file ? "Выбрать другой файл" : "Выбрать исходный файл"}
        </Button>
        <div className="destination">
          <label>
            Папка результата
            <select
              value={useDirectory && directory ? "saved" : "source"}
              disabled={busy}
              onChange={(event) =>
                setUseDirectory(event.target.value === "saved")
              }
            >
              <option value="source">Рядом с исходным файлом</option>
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
                  setUseDirectory(true);
                }
              })
            }
          >
            <FolderOpen size={16} /> Выбрать папку
          </Button>
        </div>
        {request && !preview && (
          <p className="muted" role="status">
            Проверка совместимости…
          </p>
        )}
        {preview?.error && (
          <p className="problem" role="alert">
            {preview.error}
          </p>
        )}
        {preview?.path && (
          <div role="status">
            <strong>Итоговый файл</strong>
            <p className="path">{preview.path}</p>
            <p className="muted">
              Сохраняется результат последнего шага. Если имя уже занято,
              FileForge добавит суффикс.
            </p>
          </div>
        )}
        <Button
          disabled={busy || !preview?.path || !request}
          onClick={() =>
            void act(async () => {
              if (!request) return;
              await ipc.submitRecipe(request);
              onSubmit();
            })
          }
        >
          Запустить
        </Button>
      </Card>
    </div>
  );
}
