import { spawn } from "node:child_process";
import { mkdtemp, rm } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium, expect } from "@playwright/test";

export async function skipTour(page) {
  await expect(
    page.getByRole("button", {
      name: "Обучение",
      exact: true,
      includeHidden: true,
    }),
  ).toBeEnabled();
  const skip = page.getByRole("button", { name: "Пропустить", exact: true });
  if (await skip.isVisible()) await skip.click();
}

export async function withFileForge(executable, args, verify) {
  const requestedPort = Number(process.env.FILEFORGE_SMOKE_PORT ?? 0);
  if (
    !Number.isInteger(requestedPort) ||
    requestedPort < 0 ||
    requestedPort > 65535
  )
    throw Error("Invalid FILEFORGE_SMOKE_PORT");
  const portProbe = createServer();
  await new Promise((ok, fail) =>
    portProbe.once("error", fail).listen(requestedPort, "127.0.0.1", ok),
  );
  const port = portProbe.address().port;
  const endpoint = "http://127.0.0.1:" + port;
  await new Promise((ok) => portProbe.close(ok));
  const profile = await mkdtemp(join(tmpdir(), "fileforge-smoke-"));
  if (
    dirname(resolve(profile)) !== resolve(tmpdir()) ||
    !basename(profile).startsWith("fileforge-smoke-")
  )
    throw Error("Unexpected smoke profile path");
  const { SystemRoot: windows } = process.env;
  const appEnv = Object.fromEntries(
    Object.entries(process.env).filter(([key]) => key.toLowerCase() !== "path"),
  );
  const child = spawn(executable, args, {
    windowsHide: true,
    stdio: "ignore",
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
    page.setDefaultTimeout(15000);
    await verify({ page, pid: child.pid });
  } finally {
    try {
      if (browser) await browser.close();
    } finally {
      if (child.exitCode === null) child.kill();
      await Promise.race([exited, delay(3000)]);
      await rm(profile, {
        recursive: true,
        force: true,
        maxRetries: 10,
        retryDelay: 300,
      });
    }
  }
}
