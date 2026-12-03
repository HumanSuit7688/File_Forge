import type { Direction } from "../documents/ipc";
import type { Container, MediaAction } from "../media/ipc";
import type { PdfAction } from "../pdf/ipc";
import type { DataDirection, RecipeStep } from "../types";

export function key(step: RecipeStep): string {
  switch (step.kind) {
    case "data":
      return step.operationId;
    case "document":
      return `document.${step.source}.${step.target}`;
    case "archive":
      return `archive.${step.action.kind}`;
    case "pdfaction":
      return `pdf.${step.action.kind}`;
    case "media":
      return `media.${step.action.kind}`;
    default:
      return step.kind;
  }
}

const pdfActions: { label: string; action: PdfAction }[] = [
  { label: "Объединить PDF", action: { kind: "merge" } },
  { label: "Сжать PDF", action: { kind: "compress" } },
  { label: "Извлечь текст из PDF", action: { kind: "text" } },
  {
    label: "Изменить страницы PDF",
    action: { kind: "organize", pages: [{ page: 1, rotation: 0 }] },
  },
  {
    label: "Извлечь страницы PDF",
    action: { kind: "extract", pages: [{ page: 1, rotation: 0 }] },
  },
  { label: "Разделить PDF", action: { kind: "split", pagesPerFile: 1 } },
  {
    label: "Сохранить страницы PDF как изображения",
    action: { kind: "raster", first: 1, last: 1, format: "png", pixels: 1600 },
  },
];

export const videoCodecs = {
  mp4: ["h264", "hevc"],
  mov: ["h264", "hevc"],
  mkv: ["h264", "hevc", "vp9"],
  avi: ["mpeg4"],
  webm: ["vp9"],
} as const;
export const audioFormats: Container[] = ["mp3", "wav", "flac", "ogg", "aac"];

const mediaActions: { label: string; action: MediaAction }[] = [
  {
    label: "Перекодировать видео",
    action: {
      kind: "video",
      container: "mp4",
      codec: "h264",
      height: null,
      fps: null,
      videoKbps: 3500,
      audioKbps: 160,
    },
  },
  {
    label: "Конвертировать или извлечь звук",
    action: { kind: "audio", container: "mp3", audioKbps: 160 },
  },
  {
    label: "Сменить контейнер видео без перекодирования",
    action: { kind: "remux", container: "mkv" },
  },
];

export function extraOptions(
  documents: Direction[],
): { label: string; step: RecipeStep }[] {
  return [
    {
      label: "Создать архив",
      step: { kind: "archive", action: { kind: "create", format: "zip" } },
    },
    {
      label: "Распаковать архив",
      step: { kind: "archive", action: { kind: "extract" } },
    },
    ...documents.map(({ source, target }) => ({
      label: `${source === "markdown" ? "Markdown" : source.toUpperCase()} → ${target === "markdown" ? "Markdown" : target.toUpperCase()}`,
      step: { kind: "document" as const, source, target },
    })),
    ...pdfActions.map(({ label, action }) => ({
      label,
      step: { kind: "pdfaction" as const, action },
    })),
    ...mediaActions.map(({ label, action }) => ({
      label,
      step: { kind: "media" as const, action, startMs: 0, endMs: null },
    })),
  ];
}

function format(
  step: RecipeStep,
  output: boolean,
  directions: DataDirection[],
) {
  switch (step.kind) {
    case "image":
      return "image";
    case "pdf":
      return output ? "pdf" : "image";
    case "document":
      return output ? step.target : step.source;
    case "data":
      return directions.find((item) => item.id === step.operationId)?.[
        output ? "output" : "input"
      ];
    case "media":
      return step.action.kind === "audio" ? "audio" : "video";
    case "archive":
      return step.action.kind === "create"
        ? output
          ? "archive"
          : "anyFile"
        : output
          ? "folder"
          : "archive";
    case "pdfaction": {
      if (!output) return "pdf";
      if (step.action.kind === "text") return "txt";
      if (step.action.kind === "split" || step.action.kind === "raster")
        return "folder";
      return "pdf";
    }
  }
}

export function follows(
  previous: RecipeStep,
  next: RecipeStep,
  directions: DataDirection[],
) {
  if (next.kind === "pdfaction" && next.action.kind === "merge") return false;
  const output = format(previous, true, directions);
  const input = format(next, false, directions);
  return Boolean(
    output &&
    (output === input ||
      (output === "video" && input === "audio") ||
      (input === "anyFile" && output !== "folder")),
  );
}
