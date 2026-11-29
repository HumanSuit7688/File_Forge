import type { Codec, Container } from "../media/ipc";
import type { PdfAction } from "../pdf/ipc";
import type { RecipeStep } from "../types";
import { audioFormats, videoCodecs } from "./operations";

type Extra = Extract<RecipeStep, { kind: "media" | "pdfaction" }>;
const videoFormats = Object.keys(videoCodecs) as (keyof typeof videoCodecs)[];

function NumberField({
  label,
  value,
  change,
  min,
  max,
  step = 1,
}: {
  label: string;
  value: number | "";
  change: (value: string) => void;
  min: number;
  max: number;
  step?: number;
}) {
  return (
    <label className="pdf-select">
      {label}
      <input
        type="number"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(event) => change(event.target.value)}
      />
    </label>
  );
}

export function StepFields({
  step,
  change,
}: {
  step: Extra;
  change: (step: RecipeStep) => void;
}) {
  if (step.kind === "media") {
    const { action } = step;
    const formats = action.kind === "audio" ? audioFormats : videoFormats;
    const codecs =
      videoCodecs[action.container as keyof typeof videoCodecs] ?? [];
    return (
      <>
        <label className="pdf-select">
          Формат результата
          <select
            value={action.container}
            onChange={(event) => {
              const container = event.target.value as Container;
              change({
                ...step,
                action:
                  action.kind === "video"
                    ? {
                        ...action,
                        container,
                        codec:
                          videoCodecs[container as keyof typeof videoCodecs][0],
                      }
                    : { ...action, container },
              });
            }}
          >
            {formats.map((format) => (
              <option key={format} value={format}>
                {format.toUpperCase()}
              </option>
            ))}
          </select>
        </label>
        {action.kind === "video" && (
          <>
            <label className="pdf-select">
              Видеокодек
              <select
                value={action.codec}
                onChange={(event) =>
                  change({
                    ...step,
                    action: { ...action, codec: event.target.value as Codec },
                  })
                }
              >
                {codecs.map((codec) => (
                  <option key={codec} value={codec}>
                    {codec.toUpperCase()}
                  </option>
                ))}
              </select>
            </label>
            <label className="pdf-select">
              Высота видео
              <select
                value={action.height ?? ""}
                onChange={(event) =>
                  change({
                    ...step,
                    action: {
                      ...action,
                      height: Number(event.target.value) || null,
                    },
                  })
                }
              >
                <option value="">Исходная</option>
                {[360, 480, 720, 1080, 1440, 2160].map((height) => (
                  <option key={height} value={height}>
                    {height}p
                  </option>
                ))}
              </select>
            </label>
            <NumberField
              label="Кадров в секунду"
              min={12}
              max={60}
              value={action.fps ?? ""}
              change={(value) =>
                change({
                  ...step,
                  action: { ...action, fps: value ? Number(value) : null },
                })
              }
            />
            <NumberField
              label="Битрейт видео, кбит/с"
              min={100}
              max={30000}
              value={action.videoKbps}
              change={(value) =>
                change({
                  ...step,
                  action: { ...action, videoKbps: Number(value) },
                })
              }
            />
          </>
        )}
        {action.kind !== "remux" && (
          <>
            <NumberField
              label="Битрейт звука, кбит/с"
              min={32}
              max={320}
              value={action.audioKbps}
              change={(value) =>
                change({
                  ...step,
                  action: { ...action, audioKbps: Number(value) },
                })
              }
            />
            <NumberField
              label="Начало, секунд"
              min={0}
              max={7200}
              step={0.001}
              value={step.startMs / 1000}
              change={(value) =>
                change({ ...step, startMs: Math.round(Number(value) * 1000) })
              }
            />
            <NumberField
              label="Конец, секунд"
              min={0}
              max={7200}
              step={0.001}
              value={step.endMs === null ? "" : step.endMs / 1000}
              change={(value) =>
                change({
                  ...step,
                  endMs: value ? Math.round(Number(value) * 1000) : null,
                })
              }
            />
          </>
        )}
      </>
    );
  }

  const { action } = step;
  const update = (action: PdfAction) => change({ ...step, action });
  if (action.kind === "split") {
    return (
      <NumberField
        label="Страниц на файл"
        min={1}
        max={500}
        value={action.pagesPerFile}
        change={(value) => update({ ...action, pagesPerFile: Number(value) })}
      />
    );
  }
  if (action.kind === "raster") {
    return (
      <>
        <NumberField
          label="Первая страница"
          min={1}
          max={500}
          value={action.first}
          change={(value) => update({ ...action, first: Number(value) })}
        />
        <NumberField
          label="Последняя страница"
          min={1}
          max={500}
          value={action.last}
          change={(value) => update({ ...action, last: Number(value) })}
        />
        <NumberField
          label="Длинная сторона, пикселей"
          min={300}
          max={2400}
          value={action.pixels}
          change={(value) => update({ ...action, pixels: Number(value) })}
        />
        <label className="pdf-select">
          Формат страниц
          <select
            value={action.format}
            onChange={(event) =>
              update({
                ...action,
                format: event.target.value === "jpeg" ? "jpeg" : "png",
              })
            }
          >
            <option value="png">PNG</option>
            <option value="jpeg">JPEG</option>
          </select>
        </label>
      </>
    );
  }
  if (action.kind === "organize" || action.kind === "extract") {
    return (
      <div className="pdf-select">
        {action.pages.map(({ page, rotation }, index) => (
          <div key={index} className="destination">
            <NumberField
              label={`Страница ${index + 1} по порядку`}
              min={1}
              max={500}
              value={page}
              change={(value) =>
                update({
                  ...action,
                  pages: action.pages.map((entry, i) =>
                    i === index ? { ...entry, page: Number(value) } : entry,
                  ),
                })
              }
            />
            <label>
              Поворот
              <select
                value={rotation}
                onChange={(event) =>
                  update({
                    ...action,
                    pages: action.pages.map((entry, i) =>
                      i === index
                        ? { ...entry, rotation: Number(event.target.value) }
                        : entry,
                    ),
                  })
                }
              >
                {[0, 90, 180, 270].map((angle) => (
                  <option key={angle} value={angle}>
                    {angle}°
                  </option>
                ))}
              </select>
            </label>
            <button
              type="button"
              disabled={action.pages.length === 1}
              onClick={() =>
                update({
                  ...action,
                  pages: action.pages.filter((_, i) => index !== i),
                })
              }
            >
              Убрать страницу
            </button>
          </div>
        ))}
        <button
          type="button"
          disabled={action.pages.length >= 500}
          onClick={() =>
            update({
              ...action,
              pages: [
                ...action.pages,
                {
                  page: Math.min(
                    500,
                    Math.max(0, ...action.pages.map((entry) => entry.page)) + 1,
                  ),
                  rotation: 0,
                },
              ],
            })
          }
        >
          Добавить страницу
        </button>
      </div>
    );
  }
  return null;
}
