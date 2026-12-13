# Build and launch AiN. `make` (or `make run`) builds the app and starts it (a debug build);
# `make try` does the same beside an installed AiN, without touching its settings;
# `make release` builds an optimised binary and launches it.
#
# Needs GNU make and cargo on PATH; bun too on Windows (it fetches sherpa-onnx's archive) and for
# `make check`. Works from PowerShell, cmd, Git Bash and Linux shells: the recipes use only commands
# that read the same in cmd.exe and sh.

SHERPA_DIR := vendor/sherpa-onnx
ifeq ($(OS),Windows_NT)
  EXE := .exe
  # Windows' sherpa-onnx archive is over GitHub's file limit, so it is fetched, not committed.
  SHERPA_ARCHIVE := $(SHERPA_DIR)/$(strip $(foreach w,$(file < $(SHERPA_DIR)/SHA256SUMS),$(if $(findstring -win-x64-,$(w)),$(w))))
endif
APP := target/release/ain$(EXE)

.PHONY: run try release package deps test check clean
.DEFAULT_GOAL := run

## run: build and launch the app (debug build)
run: deps
	cargo run -p ain

## try: launch a debug build beside an installed AiN: its own settings folder (target/try) and its
## island lower on the screen. Any AIN_* variable given on the command line reaches it, e.g.
## `make try AIN_TRY_TAB=clock` or `make try AIN_TRY_COMMAND=overview.show` (see the README)
try: export AIN_HOME := $(CURDIR)/target/try
try: export AIN_ISLAND_TOP ?= 300
try: deps
	cargo run -p ain

## release: build an optimised binary (no installer) and launch it
release: deps
	cargo build --release --locked -p ain
	$(APP)

## package: installers for this OS, into target/packages (needs cargo-packager)
package: deps
	cd crates/ain && cargo packager --release

## deps: on Windows, the sherpa-onnx archive
deps: $(SHERPA_ARCHIVE)

ifdef SHERPA_ARCHIVE
$(SHERPA_ARCHIVE):
	bun scripts/sherpa-onnx-windows.ts
endif

## test: every Rust test, with this OS's backends
test: deps
	cargo test --workspace

## check: every pre-commit and pre-push hook, as CI runs them
check: deps
	bun install
	prek run --all-files --hook-stage pre-push

## clean: remove build output
clean:
	cargo clean
