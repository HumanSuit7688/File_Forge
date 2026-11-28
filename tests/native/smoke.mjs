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
const executable = resolve("src-tauri", "target", mode, "fileforge.exe");
const profile = await mkdtemp(join(tmpdir(), "fileforge-smoke-"));
if (
  dirname(resolve(profile)) !== resolve(tmpdir()) ||
  !basename(profile).startsWith("fileforge-smoke-")
)
  throw Error("Unexpected smoke profile path");
const portProbe = createServer();
await new Promise((ok, fail) =>
  portProbe.once("error", fail).listen(0, "127.0.0.1", ok),
);
const port = portProbe.address().port;
await new Promise((ok) => portProbe.close(ok));
const endpoint = "http://127.0.0.1:" + port;
const child = spawn(executable, [], {
  windowsHide: true,
  env: {
    ...process.env,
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
            return (await fetch(endpoint + "/json/version")).status;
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
    page.getByRole("heading", { name: "Рабочая область" }),
  ).toBeVisible();
  const run = page.getByRole("button", { name: "Запустить проверку" });
  if (mode === "debug") {
    await run.click();
    await expect(page.getByText("Завершено", { exact: true })).toHaveCount(1);
    await page.getByRole("button", { name: "Вся очередь" }).click();
    // Submit without a UI refresh: the second row must arrive through native events.
    await page.evaluate(() =>
      window.__TAURI_INTERNALS__.invoke("submit_job", {
        request: { operationId: "dev.check-contract", options: {} },
      }),
    );
    await expect(page.getByText("Завершено", { exact: true })).toHaveCount(2);
    await page.reload();
    await expect(page.getByText("Завершено", { exact: true })).toHaveCount(2);
  } else {
    await expect(page.getByText("Пока нет доступных операций")).toBeVisible();
    await expect(run).toHaveCount(0);
    const rejection = await page.evaluate(async () => {
      try {
        await window.__TAURI_INTERNALS__.invoke("submit_job", {
          request: { operationId: "dev.check-contract", options: {} },
        });
      } catch (error) {
        return error.code;
      }
      return null;
    });
    expect(rejection).toBe("unknown_operation");
  }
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
