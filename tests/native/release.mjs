import { execFile } from "node:child_process";
import { mkdir, readFile, readdir, writeFile } from "node:fs/promises";
import { basename, join, resolve } from "node:path";
import { promisify } from "node:util";
import { crc32, deflateSync } from "node:zlib";
import { expect } from "@playwright/test";
import { skipTour, withFileForge } from "./session.mjs";

const run = promisify(execFile);
const [phase, target, directory] = process.argv.slice(2);
if (!["baseline", "upgrade"].includes(phase) || !target || !directory)
  throw Error(
    "Usage: release.mjs baseline|upgrade <installed executable> <fixture directory>",
  );
const executable = resolve(target);
const root = resolve(directory);
const source = join(root, "Снимок с пробелами.png");
const preset = "Проверка обновления";

function imageFixture() {
  const chunk = (name, data) => {
    const fields = Buffer.concat([Buffer.from(name), data]);
    const length = Buffer.alloc(4);
    const checksum = Buffer.alloc(4);
    length.writeUInt32BE(data.length);
    checksum.writeUInt32BE(crc32(fields));
    return Buffer.concat([length, fields, checksum]);
  };
  const width = 320;
  const height = 200;
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8;
  header[9] = 6;
  const stride = width * 4 + 1;
  const rows = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      rows.set([x % 256, y, (x + y) % 256, x % 256], y * stride + 1 + x * 4);
    }
  }
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(rows)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

const image = imageFixture();
const invoke = (page, command, args) =>
  page.evaluate(
    ({ command, args }) => window.__TAURI_INTERNALS__.invoke(command, args),
    { command, args },
  );
const navigate = (page, name) =>
  page
    .getByRole("navigation")
    .getByRole("button", { name, exact: true })
    .click();

async function completed(page, count) {
  let jobs;
  await expect
    .poll(
      async () => {
        jobs = (await invoke(page, "queue_snapshot")).jobs.filter(
          (job) => job.status === "succeeded",
        );
        return jobs.length;
      },
      { timeout: 40000, intervals: [20, 50, 100] },
    )
    .toBe(count);
  return jobs;
}

async function independentlyDecode(paths) {
  const script = [
    "$ErrorActionPreference='Stop'",
    "Add-Type -AssemblyName System.Drawing",
    "foreach ($path in (ConvertFrom-Json $env:FILEFORGE_VERIFY_IMAGES)) {",
    "  $bitmap=[Drawing.Bitmap]::new([string]$path)",
    "  try {",
    "    if ($bitmap.Width -ne 320 -or $bitmap.Height -ne 200) { throw 'Dimensions changed' }",
    "    if ($bitmap.RawFormat.Guid -ne [Drawing.Imaging.ImageFormat]::Jpeg.Guid) { throw 'Expected JPEG' }",
    "    $null=$bitmap.GetPixel(22,43)",
    "  } finally { $bitmap.Dispose() }",
    "}",
  ].join("\n");
  await run(
    "powershell.exe",
    [
      "-NoProfile",
      "-NonInteractive",
      "-EncodedCommand",
      Buffer.from(script, "utf16le").toString("base64"),
    ],
    {
      env: { ...process.env, FILEFORGE_VERIFY_IMAGES: JSON.stringify(paths) },
      timeout: 20000,
      windowsHide: true,
    },
  );
}

async function mediaLoad(page, pid, ffmpeg) {
  const segment = join(root, "Фрагмент для замера.mkv");
  const clip = join(root, "Видео под нагрузкой.mkv");
  const runMedia = (args) =>
    run(ffmpeg, ["-v", "error", "-n", ...args], {
      timeout: 20000,
      windowsHide: true,
    });
  await runMedia([
    "-f",
    "lavfi",
    "-i",
    "testsrc2=size=960x540:rate=24:duration=2.5",
    "-c:v",
    "libx264",
    "-preset",
    "ultrafast",
    "-threads:v",
    "2",
    segment,
  ]);
  await runMedia([
    "-stream_loop",
    "60",
    "-i",
    segment,
    "-t",
    "140",
    "-c",
    "copy",
    clip,
  ]);
  const picker = await readFile(resolve("tests/native/pick-file.ps1"), "utf8");
  const choose = (path) =>
    run(
      "powershell.exe",
      [
        "-NoProfile",
        "-NonInteractive",
        "-EncodedCommand",
        Buffer.from(picker, "utf16le").toString("base64"),
      ],
      {
        timeout: 23000,
        windowsHide: true,
        env: {
          ...process.env,
          FILEFORGE_TEST_PID: String(pid),
          FILEFORGE_TEST_INPUT: path,
        },
      },
    );
  await navigate(page, "Видео и аудио");
  await page.getByRole("button", { name: "FFmpeg", exact: true }).click();
  await page.getByRole("button", { name: "Указать путь", exact: true }).click();
  await choose(ffmpeg);
  await page
    .getByRole("button", { name: "Выбрать медиафайл", exact: true })
    .click();
  await choose(clip);
  await expect(
    page.getByRole("heading", { name: basename(clip), exact: true }),
  ).toBeVisible();
  const selects = page.getByRole("combobox");
  await selects.nth(1).selectOption("mkv");
  await selects.nth(2).selectOption("hevc");
  await page.getByLabel("Частота кадров").selectOption("60");
  await page
    .getByRole("button", { name: "Запустить обработку", exact: true })
    .click();
  await expect(page.getByRole("progressbar")).toBeVisible({ timeout: 25000 });
  const navigationStarted = performance.now();
  await navigate(page, "Главная");
  await expect(
    page.getByRole("heading", { name: "Работа с файлами" }),
  ).toBeVisible();
  const ui = Math.round(performance.now() - navigationStarted);
  const sampled = await run(
    "powershell.exe",
    [
      "-NoProfile",
      "-NonInteractive",
      "-Command",
      "Get-Process -Name ffmpeg -ErrorAction SilentlyContinue | Where-Object Path -EQ $env:FILEFORGE_MEASURE_ENGINE | ForEach-Object { ([math]::Round($_.PeakWorkingSet64 / 1MB, 1)).ToString([Globalization.CultureInfo]::InvariantCulture) }",
    ],
    {
      windowsHide: true,
      env: { ...process.env, FILEFORGE_MEASURE_ENGINE: ffmpeg },
    },
  );
  const memory = sampled.stdout.trim();
  expect(Number(memory)).toBeGreaterThan(0);
  await navigate(page, "Очередь");
  const start = performance.now();
  await page.getByRole("button", { name: "Отменить", exact: true }).click();
  await expect(page.getByText("Отменено", { exact: true })).toBeVisible({
    timeout: 8000,
  });
  const stop = Math.round(performance.now() - start);
  const active = await run(
    "powershell.exe",
    [
      "-NoProfile",
      "-NonInteractive",
      "-Command",
      "(Get-Process -Name ffmpeg -ErrorAction SilentlyContinue | Where-Object Path -EQ $env:FILEFORGE_MEASURE_ENGINE | Measure-Object).Count",
    ],
    {
      windowsHide: true,
      env: { ...process.env, FILEFORGE_MEASURE_ENGINE: ffmpeg },
    },
  );
  expect(active.stdout.trim()).toBe("0");
  expect(
    (await readdir(root)).some(
      (name) =>
        name.startsWith(".fileforge-media-") ||
        name.startsWith("Видео под нагрузкой ("),
    ),
  ).toBe(false);
  console.log(
    `FFmpeg 960×540 at 60 fps: ${memory} MiB peak observed, UI navigation ${ui} ms, cancellation ${stop} ms`,
  );
}

async function batch(page, count, previous) {
  const files = Array.from({ length: count }, (_, index) =>
    join(root, `Набор ${count} — ${index + 1}.png`),
  );
  for (const file of files) await writeFile(file, image, { flag: "wx" });
  await run(executable, ["--open-in-fileforge", ...files], {
    timeout: 10000,
    windowsHide: true,
  });
  const submit = page.getByRole("button", {
    name: "Запустить конвертацию",
    exact: true,
  });
  await expect(
    page.getByText(basename(files.at(-1)), { exact: true }),
  ).toBeVisible({ timeout: 15000 });
  await expect(submit).toBeEnabled();
  const start = performance.now();
  await submit.click();
  const jobs = await completed(page, count + previous);
  const ms = Math.round(performance.now() - start);
  const newJobs = jobs.slice(previous);
  await independentlyDecode(newJobs.map((job) => job.output.path));
  for (const file of files) expect(await readFile(file)).toEqual(image);
  console.log(
    `Batch ${count}: ${ms} ms, ${newJobs.length} JPEG files independently decoded, sources intact`,
  );
}

if (phase === "baseline") {
  await mkdir(root, { recursive: true });
  await writeFile(source, image, { flag: "wx" });
  await withFileForge(
    executable,
    ["--open-in-fileforge", source],
    async ({ page }) => {
      await page
        .getByRole("button", { name: "Запустить конвертацию", exact: true })
        .click();
      const [job] = await completed(page, 1);
      await independentlyDecode([job.output.path]);
      await invoke(page, "set_parallelism", { policy: "sequential" });
      await invoke(page, "save_preset", {
        name: preset,
        recipe: {
          version: 1,
          steps: [
            {
              kind: "image",
              options: {
                target: "jpeg",
                quality: 83,
                background: [255, 255, 255],
                conflict: "suffix",
              },
            },
          ],
        },
      });
      console.log("0.6.0 wrote the baseline history, preference and preset");
    },
  );
} else {
  await withFileForge(executable, [], async ({ page, pid }) => {
    await skipTour(page);
    const baseline = await invoke(page, "history");
    expect(baseline).toHaveLength(1);
    expect(baseline[0].name).toBe(basename(source));
    expect(await invoke(page, "settings")).toMatchObject({
      parallelism: "sequential",
    });
    expect(await invoke(page, "presets")).toEqual([
      expect.objectContaining({ name: preset }),
    ]);
    await navigate(page, "История");
    await page
      .getByRole("button", { name: /Повторить: Снимок с пробелами/ })
      .click();
    const [replay] = await completed(page, 1);
    expect(replay.id).toBeGreaterThan(baseline[0].id);
    expect(replay.output.path).toBe(join(root, "Снимок с пробелами (1).jpg"));
    await independentlyDecode([baseline[0].output.path, replay.output.path]);
    expect(await readFile(source)).toEqual(image);

    await navigate(page, "Настройки");
    await page
      .getByRole("button", { name: "Лицензии сторонних компонентов" })
      .click();
    for (const title of [
      "Библиотеки FileForge",
      "qpdf 12.4.2",
      "PDFium 160.0.8179.0",
    ]) {
      await page
        .getByRole("button", { name: "Лицензия: " + title, exact: true })
        .click();
      const text = page.getByLabel("Текст лицензии: " + title);
      await expect(text).toBeVisible();
      expect((await text.textContent()).length).toBeGreaterThan(1000);
    }
    await expect(page.getByRole("alert")).toHaveCount(0);
    await invoke(page, "set_parallelism", { policy: "balanced" });
    await batch(page, 20, 1);
    await batch(page, 100, 21);
    const memory = await run(
      "powershell.exe",
      [
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "([math]::Round((Get-Process -Id ([int]$env:FILEFORGE_TEST_PROCESS)).PeakWorkingSet64 / 1MB, 1))",
      ],
      {
        env: { ...process.env, FILEFORGE_TEST_PROCESS: String(pid) },
        timeout: 10000,
        windowsHide: true,
      },
    );
    console.log(
      `FileForge peak working set during upgrade checks and batches: ${memory.stdout.trim()} MiB (WebView2 separate)`,
    );
    if (process.env.FILEFORGE_TEST_FFMPEG) {
      await mediaLoad(page, pid, resolve(process.env.FILEFORGE_TEST_FFMPEG));
    }
    console.log(
      "Upgrade retained the history, preset, preference and original. Licenses open locally.",
    );
  });
}
