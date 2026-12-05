// Builds the native messaging host and places it where Tauri's `externalBin` expects it
// (`src-tauri/binaries/<name>-<target triple>`). Used by `bun run bundle`.
// `tauri build --target <triple>` sets TAURI_ENV_TARGET_TRIPLE; otherwise the host triple is used.
import { $ } from "bun";
import { mkdirSync } from "node:fs";

const host = (await $`rustc -vV`.text()).match(/^host: (.+)$/m)?.[1];
const triple = process.env.TAURI_ENV_TARGET_TRIPLE || host;
if (!triple) throw new Error("cannot determine the Rust target triple");
const extension = triple.includes("windows") ? ".exe" : "";
const cross = triple !== host;

if (cross) {
  await $`cargo build --release -p hizir-native-host --target ${triple}`.cwd("..");
} else {
  await $`cargo build --release -p hizir-native-host`.cwd("..");
}
const built = cross ? `../target/${triple}/release` : "../target/release";
mkdirSync("src-tauri/binaries", { recursive: true });
await $`cp ${built}/hizir-native-host${extension} src-tauri/binaries/hizir-native-host-${triple}${extension}`;
console.log(`sidecar ready for ${triple}`);
