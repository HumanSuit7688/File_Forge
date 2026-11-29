import { mkdtemp, rm, rmdir, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect } from "@playwright/test";
import { withFileForge } from "./session.mjs";

const executable = resolve(
  process.argv[2] ?? "src-tauri/target/debug/fileforge.exe",
);
const folder = await mkdtemp(join(tmpdir(), "fileforge-intake-"));
const inputs = [
  "Данные из Проводника.json",
  "Офисный документ.docx",
  "Запись.wav",
  "Сканы.pdf",
  "Архив.zip",
];
try {
  await Promise.all(inputs.map((name) => writeFile(join(folder, name), "{}")));
  await withFileForge(
    executable,
    ["--open-in-fileforge", ...inputs.map((name) => join(folder, name))],
    async ({ page }) => {
      const main = page.getByRole("main");
      await expect(
        main.getByRole("heading", { name: "Работа с файлами" }),
      ).toBeVisible();
      const row = (name) =>
        main.getByRole("listitem").filter({ hasText: name });
      await expect(row(inputs[1])).toContainText("Документы");
      await expect(row(inputs[2])).toContainText("Видео и аудио");
      await expect(row(inputs[3])).toContainText("PDF");
      await expect(row(inputs[4])).toContainText("Нет доступных операций");
      await main.getByRole("button", { name: `Открыть ${inputs[0]}` }).click();
      await expect(
        main.getByRole("heading", { name: "Конвертация данных" }),
      ).toBeVisible();
      await expect(main.getByText(inputs[0], { exact: true })).toBeVisible();

      await page
        .getByRole("button", { name: "Автоматизация", exact: true })
        .click();
      const step = main.getByLabel("Операция шага 1");
      await expect(
        step.locator('option[value="document.docx.pdf"]'),
      ).toHaveCount(1);
      await step.selectOption("document.docx.pdf");
      await main.getByRole("button", { name: "Добавить шаг" }).click();
      const next = main.getByLabel("Операция шага 2");
      await expect(next.locator('option[value="pdf.compress"]')).toHaveCount(1);
      await expect(next.locator('option[value="pdf.merge"]')).toHaveCount(0);
      await expect(step.locator('option[value="media.video"]')).toHaveCount(1);
    },
  );
  console.log("Windows file routing and preset catalog passed");
} finally {
  await Promise.all(
    inputs.map((name) => rm(join(folder, name), { force: true })),
  );
  await rmdir(folder);
}
