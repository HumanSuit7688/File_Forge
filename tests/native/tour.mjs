import { mkdtemp, rm, rmdir, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect } from "@playwright/test";
import { withFileForge } from "./session.mjs";

const executable = resolve(
  process.argv[2] ?? "src-tauri/target/debug/fileforge.exe",
);
const folder = await mkdtemp(join(tmpdir(), "fileforge-tour-"));
const filename = "Данные для обучения.json";
const source = join(folder, filename);
const dismissed = (page) =>
  page.evaluate(async () => {
    const settings = await window.__TAURI_INTERNALS__.invoke("settings");
    return settings.tourDismissed;
  });
const trainingButton = (page) =>
  page.getByRole("button", {
    name: "Обучение",
    exact: true,
    includeHidden: true,
  });

try {
  await writeFile(source, '{"name":"example"}');
  await withFileForge(
    executable,
    ["--open-in-fileforge", source],
    async ({ page }) => {
      await expect(trainingButton(page)).toBeEnabled();
      await expect(page.getByRole("dialog")).toHaveCount(0);
      await expect(page.getByText(filename, { exact: true })).toBeVisible();
      expect(await dismissed(page)).toBe(false);
    },
  );

  await withFileForge(executable, [], async ({ page }) => {
    const tour = page.getByRole("dialog");
    const next = tour.getByRole("button", { name: "Далее" });
    const first = tour.getByRole("heading", { name: "Добавьте файлы" });
    await expect(first).toBeFocused();
    await expect(tour.locator(".app-tour-shade")).toHaveCSS(
      "clip-path",
      /^path\(/,
    );
    await page.keyboard.press("Tab");
    await expect(
      tour.getByRole("button", { name: "Пропустить" }),
    ).toBeFocused();
    await next.click();
    await expect(tour.getByText("Шаг 2 из 5", { exact: false })).toBeVisible();
    await tour.getByRole("button", { name: "Назад" }).click();
    await expect(first).toBeFocused();
    await page.setViewportSize({ width: 640, height: 520 });
    await page.emulateMedia({ colorScheme: "dark" });
    await next.click();
    await next.click();
    await next.click();
    await next.click();
    await expect(tour.getByRole("heading")).toBeFocused();
    const box = await tour.locator(".app-tour-card").boundingBox();
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.y).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(640);
    expect(box.y + box.height).toBeLessThanOrEqual(520);
    await tour.getByRole("button", { name: "Готово" }).click();
    await expect.poll(() => dismissed(page)).toBe(true);
  });

  await withFileForge(executable, [], async ({ page }) => {
    await expect(trainingButton(page)).toBeEnabled();
    await expect(page.getByRole("dialog")).toHaveCount(0);
  });

  await withFileForge(
    executable,
    ["--open-in-fileforge", source],
    async ({ page }) => {
      await expect(page.getByText(filename, { exact: true })).toBeVisible();
      await trainingButton(page).click();
      await expect(page.getByRole("dialog")).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(page.getByRole("dialog")).toHaveCount(0);
      await expect(page.getByText(filename, { exact: true })).toBeVisible();
      await expect(trainingButton(page)).toBeFocused();
    },
  );

  console.log("Windows tutorial startup, keyboard, layout and replay passed");
} finally {
  await rm(source, { force: true });
  await rmdir(folder);
}
