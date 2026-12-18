#!/usr/bin/env bun
/**
 * Registers a new platform package on npm so `release.yml` can publish it with trusted publishing,
 * without an `NPM_TOKEN` secret.
 *
 *   npm login
 *   bun npm/register.ts ain-fedora45 [more packages…]
 *
 * npm only lets a package that already exists have a trusted publisher, so for each package this:
 *   1. publishes a `0.0.0` placeholder, if the package isn't on npm yet (tagged `placeholder`, so
 *      it is never what `npm i` picks: the first release moves `latest`),
 *   2. sets its trusted publisher to `release.yml` of this repository, as the other packages have.
 * A package that already has both is left alone. npm asks for your one-time password.
 */
import { spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const SCOPE = "@satcomx00";
const REPOSITORY = "Satcomx00-x00/AiN";
const WORKFLOW = "release.yml";

const npm = (args: readonly string[], inherit = false) =>
  spawnSync("npm", args, {
    encoding: "utf8",
    stdio: inherit ? "inherit" : "pipe",
    // `npm` is `npm.cmd` on Windows.
    shell: process.platform === "win32",
  });

const register = (short: string) => {
  const name = `${SCOPE}/${short}`;
  console.log(`\n== ${name}`);

  if (npm(["view", name, "version"]).status === 0) {
    console.log("already on npm");
  } else {
    const dir = mkdtempSync(join(tmpdir(), "ain-register-"));
    const manifest = {
      name,
      version: "0.0.0",
      description: "Placeholder: the AiN release workflow publishes the real versions.",
      license: "MIT",
      repository: { type: "git", url: `git+https://github.com/${REPOSITORY}.git`, directory: "npm" },
    };
    writeFileSync(join(dir, "package.json"), `${JSON.stringify(manifest, null, 2)}\n`);
    console.log("not on npm yet: publishing a 0.0.0 placeholder");
    if (npm(["publish", dir, "--access", "public", "--tag", "placeholder"], true).status !== 0) {
      throw new Error(`could not publish ${name}`);
    }
  }

  const trusted = npm(["trust", "list", name]);
  if (trusted.status === 0 && /github/i.test(trusted.stdout)) {
    console.log("trusted publisher already set:");
    console.log(trusted.stdout);
    return;
  }
  const args = ["trust", "github", name, "--file", WORKFLOW, "--repo", REPOSITORY, "--allow-publish", "--yes"];
  if (npm(args, true).status !== 0) throw new Error(`could not set the trusted publisher of ${name}`);
  console.log(npm(["trust", "list", name]).stdout);
};

const packages = process.argv.slice(2);
if (packages.length === 0) {
  console.error("usage: bun npm/register.ts <package, e.g. ain-fedora45>…");
  process.exit(2);
}
for (const short of packages) register(short);
