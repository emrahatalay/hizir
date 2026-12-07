// Writes one store-ready copy of the extension per browser family:
//   bun extension/build.mjs [outDir]   → <outDir>/chrome and <outDir>/firefox (default dist/extension)
// The source manifest lists the permissions and background keys of both families so the folder
// can be loaded unpacked as is; store uploads must not carry the other family's keys (the Chrome
// Web Store rejects `webRequestBlocking`, AMO warns about `downloads.ui` and `service_worker`).
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const source = dirname(fileURLToPath(import.meta.url));
const out = resolve(process.argv[2] ?? join(source, "..", "dist", "extension"));
const manifest = JSON.parse(readFileSync(join(source, "manifest.json"), "utf8"));
const SKIP = new Set(["build.mjs", "manifest.json"]);

const without = (list, ...names) => list.filter((name) => !names.includes(name));

const targets = {
  chrome: {
    ...manifest,
    permissions: without(manifest.permissions, "webRequestBlocking"),
    background: { service_worker: manifest.background.service_worker },
    browser_specific_settings: undefined,
  },
  firefox: {
    ...manifest,
    permissions: without(manifest.permissions, "downloads.ui"),
    background: { scripts: manifest.background.scripts },
    key: undefined,
    minimum_chrome_version: undefined,
  },
};

for (const [name, target] of Object.entries(targets)) {
  const directory = join(out, name);
  rmSync(directory, { recursive: true, force: true });
  mkdirSync(directory, { recursive: true });
  cpSync(source, directory, { recursive: true, filter: (path) => !SKIP.has(path.slice(source.length + 1)) });
  writeFileSync(join(directory, "manifest.json"), `${JSON.stringify(target, null, 2)}\n`);
  console.log(`${name}: ${directory}`);
}
