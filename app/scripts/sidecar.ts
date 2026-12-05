// Builds the native messaging host and places it where Tauri's `externalBin` expects it
// (`src-tauri/binaries/<name>-<target triple>`). Used by `bun run bundle`.
import { $ } from "bun";
import { mkdirSync } from "node:fs";

const triple = (await $`rustc -vV`.text()).match(/^host: (.+)$/m)?.[1];
if (!triple) throw new Error("cannot determine the Rust host triple");
const extension = process.platform === "win32" ? ".exe" : "";

await $`cargo build --release -p hizir-native-host`.cwd("..");
mkdirSync("src-tauri/binaries", { recursive: true });
await $`cp ../target/release/hizir-native-host${extension} src-tauri/binaries/hizir-native-host-${triple}${extension}`;
console.log(`sidecar ready for ${triple}`);
