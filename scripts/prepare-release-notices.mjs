import { execFileSync } from "node:child_process";
import { mkdir, readFile, readdir, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const project = fileURLToPath(new URL("../", import.meta.url));
const output = join(project, ".local", "release");
const cache = join(output, "notice-sources");
await mkdir(cache, { recursive: true });

const source = (repo, commit, path = "LICENSE") =>
  `https://raw.githubusercontent.com/${repo}/${commit}/${path}`;
const upstream = {
  "alloc-stdlib@0.2.4": source(
    "dropbox/rust-alloc-no-stdlib",
    "ae42d22078b98549e987d2f03d12df7b984fde47",
  ),
  "alloc-stdlib@0.3.0": source(
    "dropbox/rust-alloc-no-stdlib",
    "0a81fd6928ea3b33c8cd484aa4575d50ffb98012",
  ),
  "selectors@0.38.0": "https://www.mozilla.org/MPL/2.0/index.txt",
  "webview2-com@0.39.1": source(
    "wravery/webview2-rs",
    "edc2caf886175ccaebe86078c9cfe1ae2a187328",
  ),
  "webview2-com-macros@0.8.1": source(
    "wravery/webview2-rs",
    "dffa41a8a46d3f5565eefbff2de57d38d399f158",
  ),
  "webview2-com-sys@0.39.1": source(
    "wravery/webview2-rs",
    "edc2caf886175ccaebe86078c9cfe1ae2a187328",
  ),
};

const text = async (path) => (await readFile(path, "utf8")).trim();

async function download(name, url) {
  const path = join(cache, `${name}.txt`);
  try {
    const cached = await text(path);
    if (cached) return cached;
  } catch (error) {
    if (error.code !== "ENOENT") throw error;
  }
  const downloaded = execFileSync(
    "curl.exe",
    [
      "--fail",
      "--location",
      "--silent",
      "--show-error",
      "--retry",
      "2",
      "--max-time",
      "40",
      url,
    ],
    { encoding: "utf8", windowsHide: true },
  );
  if (!downloaded.trim()) throw Error(`Empty license from ${url}`);
  await writeFile(path, downloaded);
  return downloaded.trim();
}

async function npmPackages() {
  const lock = JSON.parse(await text(join(project, "package-lock.json")));
  const packages = [];
  for (const [location, entry] of Object.entries(lock.packages)) {
    if (!location || (entry.dev && location !== "node_modules/tailwindcss"))
      continue;
    const directory = resolve(project, location);
    let installed;
    try {
      installed = JSON.parse(await text(join(directory, "package.json")));
    } catch (error) {
      if (entry.optional && error.code === "ENOENT") continue;
      throw error;
    }
    if (installed.version !== entry.version)
      throw Error(`Run npm ci for ${location}`);
    packages.push({
      origin: "npm",
      name: installed.name,
      version: installed.version,
      license: installed.license,
      directory,
      url: `https://www.npmjs.com/package/${installed.name}/v/${installed.version}`,
    });
  }
  return packages;
}

function rustPackages() {
  const data = JSON.parse(
    execFileSync(
      "cargo",
      [
        "metadata",
        "--locked",
        "--format-version",
        "1",
        "--filter-platform",
        "x86_64-pc-windows-msvc",
        "--manifest-path",
        "src-tauri/Cargo.toml",
      ],
      {
        cwd: project,
        encoding: "utf8",
        maxBuffer: 32 * 1024 * 1024,
        windowsHide: true,
      },
    ),
  );
  const nodes = new Map(data.resolve.nodes.map((node) => [node.id, node]));
  const seen = new Set([data.resolve.root]);
  for (const id of seen) {
    for (const dependency of nodes.get(id).deps) {
      if (dependency.dep_kinds.some(({ kind }) => kind === null))
        seen.add(dependency.pkg);
    }
  }
  return data.packages
    .filter((pkg) => pkg.id !== data.resolve.root && seen.has(pkg.id))
    .map((pkg) => ({
      origin: "crates.io",
      name: pkg.name,
      version: pkg.version,
      license: pkg.license,
      file: pkg.license_file,
      directory: dirname(pkg.manifest_path),
      url: `https://crates.io/crates/${pkg.name}/${pkg.version}`,
    }));
}

async function packageNotices(pkg) {
  const files = (await readdir(pkg.directory, { withFileTypes: true }))
    .filter(
      (entry) =>
        entry.isFile() &&
        /^(LICENSE|LICENCE|COPYING|NOTICE|UNLICENSE|COPYRIGHT)(?:[-_.].*|$)/i.test(
          entry.name,
        ),
    )
    .map((entry) => entry.name);
  if (pkg.file && !files.includes(pkg.file)) files.push(pkg.file);
  files.sort();
  const notices = [];
  for (const name of files) {
    notices.push({ name, content: await text(join(pkg.directory, name)) });
  }
  const key = `${pkg.name}@${pkg.version}`;
  if (
    !notices.length &&
    pkg.origin === "crates.io" &&
    Object.hasOwn(upstream, key)
  ) {
    const url = upstream[key];
    notices.push({ name: url, content: await download(key, url) });
  }
  if (!notices.some(({ content }) => content))
    throw Error(`Missing license for ${pkg.origin} ${key}`);
  return notices;
}

const packages = [...rustPackages(), ...(await npmPackages())].sort((a, b) =>
  `${a.origin}/${a.name}@${a.version}`.localeCompare(
    `${b.origin}/${b.name}@${b.version}`,
    "en",
  ),
);
const contents = new Map();
const rows = [];
for (const pkg of packages) {
  const notices = await packageNotices(pkg);
  const refs = notices
    .filter(({ content }) => content)
    .map(({ name, content }) => {
      if (!contents.has(content)) contents.set(content, contents.size + 1);
      return `${name} [${contents.get(content)}]`;
    });
  rows.push(
    `${pkg.origin}: ${pkg.name} ${pkg.version} — ${pkg.license ?? "see license text"}\n${pkg.url}\n${refs.join("; ")}`,
  );
}
const heading = [
  "FileForge — Third-party notices",
  "Windows x64. Resolved Rust dependencies and npm runtime packages.",
  "SQLite compiled with libsqlite3-sys is dedicated to the public domain: https://sqlite.org/copyright.html",
  "Microsoft Edge WebView2 Runtime is supplied by Microsoft: https://developer.microsoft.com/microsoft-edge/webview2/",
  "qpdf and PDFium notices are installed in their pdf-engines directories.",
].join("\n");
const body = [...contents]
  .map(([content, id]) => `[${id}]\n${content}`)
  .join("\n\n");
await writeFile(
  join(output, "THIRD-PARTY-NOTICES.txt"),
  `${heading}\n\n${rows.join("\n\n")}\n\n${body}\n`,
  "utf8",
);
console.log(`Third-party notices generated for ${packages.length} packages.`);
