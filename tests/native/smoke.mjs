// Run against a built Windows executable with its bundled frontend.
import { spawn } from "node:child_process";
import { mkdtemp, rm } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium, expect } from "@playwright/test";

const mode = process.argv[2];
if (!["debug", "release"].includes(mode))
  throw Error("Specify debug or release");
const executable = process.argv[3]
  ? resolve(process.argv[3])
  : resolve("src-tauri", "target", mode, "fileforge.exe");
const requestedPort = Number(process.env.FILEFORGE_SMOKE_PORT ?? 0);
if (
  !Number.isInteger(requestedPort) ||
  requestedPort < 0 ||
  requestedPort > 65535
)
  throw Error("Invalid FILEFORGE_SMOKE_PORT");
const profile = await mkdtemp(join(tmpdir(), "fileforge-smoke-"));
if (
  dirname(resolve(profile)) !== resolve(tmpdir()) ||
  !basename(profile).startsWith("fileforge-smoke-")
)
  throw Error("Unexpected smoke profile path");
const portProbe = createServer();
await new Promise((ok, fail) =>
  portProbe.once("error", fail).listen(requestedPort, "127.0.0.1", ok),
);
const port = portProbe.address().port;
await new Promise((ok) => portProbe.close(ok));
const endpoint = "http://127.0.0.1:" + port;
const { SystemRoot: windows } = process.env;
const appEnv = Object.fromEntries(
  Object.entries(process.env).filter(([key]) => key.toLowerCase() !== "path"),
);
const child = spawn(executable, [], {
  windowsHide: true,
  env: {
    ...appEnv,
    Path: [join(windows, "System32"), windows].join(";"),
    WEBVIEW2_USER_DATA_FOLDER: profile,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=" + port,
  },
});
const exited = new Promise((resolveExit) => {
  child.once("error", (error) => resolveExit(error.message));
  child.once("exit", (code) => resolveExit("Exit code " + code));
});
let browser;
try {
  await Promise.race([
    expect
      .poll(
        async () => {
          try {
            const response = await fetch(endpoint + "/json/version", {
              signal: AbortSignal.timeout(2000),
            });
            await response.body?.cancel();
            return response.status;
          } catch {
            return 0;
          }
        },
        { timeout: 30000 },
      )
      .toBe(200),
    exited.then((reason) => {
      throw Error("FileForge exited before WebView2 started: " + reason);
    }),
  ]);
  browser = await chromium.connectOverCDP(endpoint);
  const context = browser.contexts()[0];
  const page = context.pages()[0] ?? (await context.waitForEvent("page"));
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
  ]);
  await page.getByRole("button", { name: "PDF", exact: true }).click();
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
  await page.getByRole("button", { name: "Документы", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "Конвертация документов" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Движки", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "LibreOffice" }),
  ).toBeVisible();
  await expect(page.getByRole("heading", { name: "Pandoc" })).toBeVisible();
  await page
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
  await page.getByRole("button", { name: "Очередь", exact: true }).click();
  await expect(page.getByText("Очередь пуста")).toBeVisible();
  await page.getByRole("button", { name: "История", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "История", exact: true }),
  ).toBeVisible();
  await expect(page.getByText("Загружаем историю…")).toHaveCount(0);
  await expect(page.getByRole("alert")).toHaveCount(0);
  console.log("Windows native smoke passed (" + mode + ")");
} finally {
  if (browser) await browser.close();
  if (child.exitCode === null) child.kill();
  await Promise.race([exited, delay(3000)]);
  await rm(profile, {
    recursive: true,
    force: true,
    maxRetries: 10,
    retryDelay: 300,
  });
}
