// Fetches sherpa-onnx's Windows x64 libraries into the folder its build script reads
// (SHERPA_ONNX_ARCHIVE_DIR, in src-tauri/.cargo/config.toml) and checks them against the pinned
// SHA256SUMS. The same as .github/scripts/sherpa-onnx-windows.sh, without needing bash or curl:
// `make` runs it on Windows. Does nothing when the archive is already there and matches.
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const dir = join(import.meta.dir, "..", "src-tauri", "vendor", "sherpa-onnx");
const line = readFileSync(join(dir, "SHA256SUMS"), "utf8")
  .split("\n")
  .map((l) => l.trim().split(/\s+/))
  .find(([, name]) => name?.includes("-win-x64-"));
if (!line) throw new Error("no Windows archive in SHA256SUMS");
const [sum, name] = line as [string, string];
const version = /^sherpa-onnx-v([0-9.]+)-/.exec(name)?.[1];
const path = join(dir, name);
const sha256 = (bytes: Uint8Array) => createHash("sha256").update(bytes).digest("hex");

if (existsSync(path) && sha256(readFileSync(path)) === sum) process.exit(0);
const url = `https://github.com/k2-fsa/sherpa-onnx/releases/download/v${version}/${name}`;
console.log(`Fetching ${url}`);
const response = await fetch(url);
if (!response.ok) throw new Error(`${url}: ${response.status}`);
const bytes = new Uint8Array(await response.arrayBuffer());
if (sha256(bytes) !== sum) throw new Error(`${name}: checksum mismatch`);
writeFileSync(path, bytes);
console.log(`${name}: OK`);
