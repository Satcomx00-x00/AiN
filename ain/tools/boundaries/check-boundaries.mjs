// Module boundary guard (ADR-0001). Run from ain/: `node tools/boundaries/check-boundaries.mjs`.
// Exit 1 = violation, 2 = nothing cruised (dependency-cruiser passes silently on TypeScript it
// does not support, such as 7.0.x: that is why it runs with this folder's own TypeScript 5.9).
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const bin = fileURLToPath(new URL("node_modules/.bin/depcruise", import.meta.url));

const run = () => {
  try {
    return execFileSync(bin, ["--config", ".dependency-cruiser.cjs", "--output-type", "json", "src"], {
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
    });
  } catch (e) {
    return e.stdout ?? "";
  }
};

const { summary } = JSON.parse(run());

if (summary.totalCruised === 0) {
  console.error("dependency-cruiser cruised 0 modules: unsupported TypeScript version or wrong path");
  process.exit(2);
}
if (summary.error > 0) {
  for (const v of summary.violations) console.error(`${v.rule.name}: ${v.from} -> ${v.to}`);
  process.exit(1);
}
console.log(`boundaries ok: ${summary.totalCruised} modules`);
