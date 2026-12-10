/**
 * What the guests need from this machine, since they have no internet: the source of the revision
 * under test, the crates it depends on, and the tools and archives its build would otherwise
 * download. Each is made once and cached in vmtest/.cache.
 */
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { CMAKE_VERSION } from "../targets.ts";
import { check, run } from "./proc.ts";

export interface Rev {
  /** The commit tested: HEAD, or a commit of the working tree's tracked changes made by `git stash create`. */
  readonly sha: string;
  readonly label: string;
}

export interface Stage {
  readonly rev: Rev;
  /** The repository, checked out at the revision. */
  readonly app: string;
}

export interface Vendor {
  readonly dir: string;
  /** Each crate folder's checksum, to send a guest only the crates it lacks. */
  readonly crates: ReadonlyMap<string, string>;
}

/** What a build needs of a Rust release; its other components (docs, clippy…) stay on the server. */
const RUST_COMPONENTS = ["rustc", "cargo", "rust-std"] as const;

/** The toolchain a checkout pins in rust-toolchain.toml (`channel = "1.2.3"`), if it pins a release. */
export function pinnedRust(app: string): string | undefined {
  const file = join(app, "rust-toolchain.toml");
  if (!existsSync(file)) return undefined;
  return /^\s*channel\s*=\s*"(\d+\.\d+\.\d+)"/m.exec(readFileSync(file, "utf8"))?.[1];
}

const sha256 = (data: string | Buffer) => createHash("sha256").update(data).digest("hex");

export class Host {
  /** The repository in this checkout (holding vmtest/). */
  readonly app: string;
  readonly cache: string;

  constructor(app: string) {
    this.app = app;
    this.cache = join(app, "vmtest", ".cache");
    mkdirSync(this.cache, { recursive: true });
  }

  git(args: readonly string[]): Promise<string> {
    return check("git", ["-C", this.app, ...args]).then((s) => s.trim());
  }

  /** `ref`, or by default the working tree as it is (tracked files: untracked ones aren't sent). */
  async resolve(ref?: string): Promise<Rev> {
    if (ref) return { sha: await this.git(["rev-parse", "--verify", `${ref}^{commit}`]), label: ref };
    const head = await this.git(["rev-parse", "HEAD"]);
    // Writes a commit object only: the stash list, shared with other worktrees, is left alone.
    const dirty = await this.git(["stash", "create", "vmtest"]);
    if (dirty) return { sha: dirty, label: `working tree (on ${head.slice(0, 9)})` };
    return { sha: head, label: `HEAD (${head.slice(0, 9)})` };
  }

  /** A detached worktree at the revision: what the guests build. */
  async stage(rev: Rev, log: (s: string) => void): Promise<Stage> {
    const root = join(this.cache, "stage", rev.sha.slice(0, 12));
    const prefix = await this.git(["rev-parse", "--show-prefix"]);
    const app = join(root, prefix);
    if (existsSync(join(app, "Cargo.lock"))) return { rev, app };

    log(`staging ${rev.label}: worktree`);
    if (existsSync(root)) await this.git(["worktree", "remove", "--force", root]);
    await this.git(["worktree", "add", "--force", "--detach", root, rev.sha]);
    await this.prune("stage", 3, (dir) => this.git(["worktree", "remove", "--force", dir]).then(() => {}));
    return { rev, app };
  }

  /** The crates of the stage's Cargo.lock, vendored: one folder per lockfile. */
  async vendor(stage: Stage, log: (s: string) => void): Promise<Vendor> {
    const dir = join(this.cache, "vendor", sha256(readFileSync(join(stage.app, "Cargo.lock"))).slice(0, 12));
    if (!existsSync(join(dir, ".complete"))) {
      log("vendoring the crates (once per Cargo.lock)");
      rmSync(dir, { recursive: true, force: true });
      await check("cargo", ["vendor", "--locked", "--quiet", "--manifest-path", join(stage.app, "Cargo.toml"), dir]);
      writeFileSync(join(dir, ".complete"), "");
      await this.prune("vendor", 2, async (d) => rmSync(d, { recursive: true, force: true }));
    }
    const crates = new Map<string, string>();
    for (const name of readdirSync(dir)) {
      const sum = join(dir, name, ".cargo-checksum.json");
      if (existsSync(sum)) crates.set(name, crateSum(readFileSync(sum)));
    }
    return { dir, crates };
  }

  /** CMake's Linux build from Kitware's release, checked against its published SHA-256. */
  cmake(): Promise<string> {
    const name = `cmake-${CMAKE_VERSION}-linux-x86_64.tar.gz`;
    const base = `https://github.com/Kitware/CMake/releases/download/v${CMAKE_VERSION}`;
    return this.#once(name, async () => {
      const sums = (await download(`${base}/cmake-${CMAKE_VERSION}-SHA-256.txt`)).toString("utf8");
      const want = sums.split("\n").find((l) => l.trim().endsWith(` ${name}`))?.split(/\s+/)[0];
      const data = await download(`${base}/${name}`);
      if (!want || sha256(data) !== want) throw new Error(`${name}: checksum mismatch`);
      return data;
    });
  }

  /**
   * The Rust toolchain a revision asks for (rust-toolchain.toml), as the three installers a build
   * needs (rustc, cargo, the standard library), each checked against the SHA-256 published beside it.
   */
  rust(version: string): Promise<string[]> {
    const base = "https://static.rust-lang.org/dist";
    return Promise.all(
      RUST_COMPONENTS.map((component) => {
        const name = `${component}-${version}-x86_64-unknown-linux-gnu.tar.xz`;
        return this.#once(name, async () => {
          const want = (await download(`${base}/${name}.sha256`)).toString("utf8").trim().split(/\s+/)[0];
          const data = await download(`${base}/${name}`);
          if (!want || sha256(data) !== want) throw new Error(`${name}: checksum mismatch`);
          return data;
        });
      }),
    );
  }

  readonly #fetching = new Map<string, Promise<string>>();

  /** The cached file `name` in .cache/fetch, made by `get` once: targets asking together share it. */
  #once(name: string, get: () => Promise<Buffer>): Promise<string> {
    const file = join(this.cache, "fetch", name);
    if (existsSync(file)) return Promise.resolve(file);
    let pending = this.#fetching.get(name);
    if (!pending) {
      pending = get().then((data) => {
        mkdirSync(join(this.cache, "fetch"), { recursive: true });
        writeFileSync(file, data);
        return file;
      });
      pending.catch(() => this.#fetching.delete(name));
      this.#fetching.set(name, pending);
    }
    return pending;
  }

  /** Keeps the `keep` most recent entries of a cache folder. */
  async prune(kind: string, keep: number, remove: (dir: string) => Promise<void>): Promise<void> {
    const dir = join(this.cache, kind);
    const entries = readdirSync(dir)
      .map((n) => join(dir, n))
      .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
    for (const old of entries.slice(keep)) await remove(old);
  }
}

/**
 * A vendored crate's identity: the package checksum from .cargo-checksum.json, or for a git
 * dependency (which has none) the file's own hash. guest/vendor-sums.py computes the same.
 */
export function crateSum(checksumJson: Buffer): string {
  const pkg = (JSON.parse(checksumJson.toString("utf8")) as { package?: string | null }).package;
  return pkg ?? sha256(checksumJson);
}

async function download(url: string, tries = 3): Promise<Buffer> {
  for (let i = 1; ; i++) {
    try {
      const res = await fetch(url);
      if (!res.ok) throw new Error(`${res.status} ${res.statusText}`);
      return Buffer.from(await res.arrayBuffer());
    } catch (e) {
      const why = e instanceof Error ? (e.cause instanceof Error ? `${e.message}: ${e.cause.message}` : e.message) : String(e);
      if (i >= tries) throw new Error(`GET ${url}: ${why}`);
      await new Promise((r) => setTimeout(r, 3000 * i));
    }
  }
}

/** The tools this machine lacks, of those the runner calls. */
export async function missingTools(): Promise<string[]> {
  const missing: string[] = [];
  for (const [tool, flag] of [["git", "--version"], ["cargo", "--version"], ["bun", "--version"], ["ssh", "-V"], ["tar", "--version"]] as const) {
    const r = await run(tool, [flag]).catch(() => ({ code: 1 }));
    if (r.code !== 0) missing.push(tool);
  }
  return missing;
}
