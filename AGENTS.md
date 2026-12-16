# AGENTS.md

- Layout: a Cargo workspace at the root. `crates/ain-core/` is what the app does without a window (features, OS backends, settings, updater); `crates/ain/` is the GPUI app (island, widgets, Settings, tray, shortcuts) and holds the packaging metadata (`crates/ain/Cargo.toml`, for `cargo packager`).
- Run and test: `cargo run -p ain`, `cargo test --workspace` (or `make`, `make test`). On Windows, fetch sherpa-onnx's archive first: `bun scripts/sherpa-onnx-windows.ts` (`make` does it).
- Tooling: the root `package.json` (`ain-tools`) is only commitlint and the VM test runner (`vmtest/`, see its README); `npm/` builds the npm packages a release publishes (`docs/npm.md`).
- Docs: start at `docs/architecture.md`; testing in `docs/testing.md`, proving a change works in the real app (isolated profile, Fedora dev VM, several monitors) in `docs/verifying-changes.md`, updates in `docs/updates.md`, environment overrides in `docs/configuration.md`.
- Architecture: `docs/adr/0001-adopt-architecture-picks.md`. The crate split holds the main boundary (the core knows nothing of GPUI); inside a crate, visibility and review do.
- Checks: `prek run --all-files` (`pre-commit` hooks); add `--hook-stage pre-push` for compilers and tests. CI runs the same in `.github/workflows/ci.yml`. Setup: `prek install --prepare-hooks`, plus `bun install` at the root (a fresh worktree has no `node_modules`, and the commit-msg hook needs it).
- Commits: Conventional Commits, enforced by commitlint (commit-msg hook and CI).
- Release: merging to `main` publishes — a green CI run cuts a release for feat/fix/perf, not docs/ci/chore (README §CI and releases, `.github/workflows/release.yml`).
