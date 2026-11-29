import { test, expect } from "@playwright/test";

test("browser explains missing desktop core and preserves keyboard navigation", async ({
  page,
}) => {
  await page.goto("/");
  await page.keyboard.press("Tab");
  await expect(
    page.getByRole("link", { name: "Перейти к содержимому" }),
  ).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("main")).toBeFocused();
  await expect(page.getByRole("alert")).toContainText("Ядро недоступно");
  await expect(page.getByRole("button", { name: "Выбрать файлы" })).toHaveCount(
    0,
  );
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
