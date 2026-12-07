// Run against a built Windows executable with its bundled frontend.
import { dirname, resolve } from "node:path";
import { expect } from "@playwright/test";
import { skipTour, withFileForge } from "./session.mjs";
const mode = process.argv[2];
if (!["debug", "release"].includes(mode))
  throw Error("Specify debug or release");
const executable = process.argv[3]
  ? resolve(process.argv[3])
  : resolve("src-tauri", "target", mode, "fileforge.exe");
await withFileForge(executable, [], async ({ page }) => {
  await skipTour(page);
  await expect(
    page.getByRole("heading", { name: "Работа с файлами" }),
  ).toBeVisible();
  const navigation = page.getByRole("navigation");
  await expect(
    page.getByRole("button", { name: "Добавить файлы" }),
  ).toBeEnabled();
  await page
    .getByRole("group", { name: "Быстрые действия" })
    .getByRole("button", { name: "Изображения" })
    .click();
  await expect(
    page.getByRole("heading", { name: "Конвертация изображений" }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Выбрать файлы" }),
  ).toBeEnabled();
  const operations = await page.evaluate(() =>
    window.__TAURI_INTERNALS__.invoke("list_operations"),
  );
  expect(operations.map((operation) => operation.id)).toEqual([
    "image.convert",
    "data.csv-to-json",
    "data.json-to-csv",
    "data.json-to-yaml",
    "data.yaml-to-json",
    "data.xls-to-csv",
    "data.xlsx-to-csv",
    "data.ods-to-csv",
    "data.csv-to-xlsx",
    "archive.create",
    "archive.extract",
  ]);
  await navigation.getByRole("button", { name: "PDF", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "Работа с PDF" }),
  ).toBeVisible();
  await expect(page.getByLabel("Операция")).toBeVisible();
  if (process.env.FILEFORGE_EXPECT_PDF === "1") {
    const availability = await page.evaluate(() =>
      window.__TAURI_INTERNALS__.invoke("pdf_availability"),
    );
    expect(availability).toEqual({ qpdf: true, pdfium: true });
  }
  if (process.env.FILEFORGE_EXPECT_BUNDLED_ENGINES === "1") {
    const { documents, media } = await page.evaluate(async () => {
      const invoke = window.__TAURI_INTERNALS__.invoke;
      return {
        documents: await invoke("document_engines"),
        media: await invoke("media_engine"),
      };
    });
    expect(documents.map((engine) => engine.id)).toEqual([
      "libreoffice",
      "pandoc",
    ]);
    const engines = [
      [documents[0], "libreoffice/program/soffice.com"],
      [documents[1], "pandoc/pandoc.exe"],
      [media, "ffmpeg/bin/ffmpeg.exe"],
    ];
    for (const [engine, relative] of engines) {
      expect(engine.source).toBe("bundled");
      expect(engine.problem).toBeNull();
      expect(engine.version).toBeTruthy();
      expect(resolve(engine.path)).toBe(
        resolve(dirname(executable), "engines", relative),
      );
    }
    expect(media.capabilities.audio).toContain("mp3");
  }
  await navigation
    .getByRole("button", { name: "Документы", exact: true })
    .click();
  await expect(
    page.getByRole("heading", { name: "Конвертация документов" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Движки", exact: true }).click();
  await expect(page.getByRole("heading", { name: "LibreOffice" })).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.getByRole("heading", { name: "Pandoc" })).toBeVisible();
  await navigation
    .getByRole("button", { name: "Видео и аудио", exact: true })
    .click();
  await expect(
    page.getByRole("heading", { name: "Видео и аудио", exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "FFmpeg", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "Указать путь", exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Данные", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "Конвертация данных" }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Выбрать файл данных" }),
  ).toBeEnabled();
  await page
    .getByRole("button", { name: "Автоматизация", exact: true })
    .click();
  await expect(
    page.getByRole("heading", { name: "Пресеты и цепочки", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Добавить шаг", exact: true }),
  ).toBeEnabled();
  await page.getByRole("button", { name: "Настройки", exact: true }).click();
  await expect(page.getByLabel("Режим обработки")).toBeVisible();
  await page
    .getByRole("button", { name: "Лицензии сторонних компонентов" })
    .click();
  await expect(
    page.getByRole("heading", { name: "Лицензии сторонних компонентов" }),
  ).toBeVisible();
  await expect(
    page.getByText("Библиотеки FileForge", { exact: true }),
  ).toBeVisible();
  if (process.env.FILEFORGE_EXPECT_PDF === "1") {
    await page.getByRole("button", { name: "Лицензия: qpdf 12.4.2" }).click();
    await expect(page.getByLabel("Текст лицензии: qpdf 12.4.2")).toContainText(
      "Apache License",
    );
  }
  if (process.env.FILEFORGE_EXPECT_BUNDLED_ENGINES === "1") {
    for (const name of ["LibreOffice", "Pandoc", "FFmpeg и ffprobe"]) {
      await page.getByRole("button", { name: `Лицензия: ${name}` }).click();
      await expect(page.getByLabel(`Текст лицензии: ${name}`)).toContainText(
        /license/i,
      );
    }
  }
  await page.getByRole("button", { name: "Очередь", exact: true }).click();
  await expect(page.getByText("Очередь пуста")).toBeVisible();
  await page.getByRole("button", { name: "История", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "История", exact: true }),
  ).toBeVisible();
  await expect(page.getByText("Загружаем историю…")).toHaveCount(0);
  await expect(page.getByRole("alert")).toHaveCount(0);
  console.log("Windows native smoke passed (" + mode + ")");
});
