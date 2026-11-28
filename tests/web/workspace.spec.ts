import { test, expect } from "@playwright/test";

test("browser explains missing desktop core and preserves keyboard navigation", async ({
  page,
}) => {
  await page.goto("/");
  await expect(page.getByRole("alert")).toContainText("Ядро недоступно");
  await expect(
    page.getByRole("button", { name: "Запустить проверку" }),
  ).toHaveCount(0);
  const queue = page.getByRole("button", { name: "Очередь", exact: true });
  await queue.focus();
  await page.keyboard.press("Enter");
  await expect(
    page.getByRole("heading", { name: "Очередь задач" }),
  ).toBeVisible();
  const original = await page.locator("html").getAttribute("data-theme");
  await page.getByRole("button", { name: /тема$/ }).click();
  await expect(page.locator("html")).not.toHaveAttribute(
    "data-theme",
    original!,
  );
  await page.getByRole("button", { name: "Повторить" }).click();
  await expect(page.getByRole("alert")).toContainText("Откройте FileForge");
});
