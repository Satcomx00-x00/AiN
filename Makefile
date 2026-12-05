# Build and launch AiN. `make` (or `make run`) builds the app and starts it in dev mode, with the
# frontend hot-reloading; `make release` builds an optimised binary and launches it.
#
# Needs GNU make, bun and cargo on PATH. Works from PowerShell, cmd, Git Bash and Linux shells: the
# recipes use only commands that read the same in cmd.exe and sh, and bun for anything else.

SHERPA_DIR := ain/src-tauri/vendor/sherpa-onnx
ifeq ($(OS),Windows_NT)
  EXE := .exe
  # Windows' sherpa-onnx archive is over GitHub's file limit, so it is fetched, not committed.
  SHERPA_ARCHIVE := $(SHERPA_DIR)/$(strip $(foreach w,$(file < $(SHERPA_DIR)/SHA256SUMS),$(if $(findstring -win-x64-,$(w)),$(w))))
endif
APP := ain/src-tauri/target/release/ain$(EXE)

.PHONY: run release deps test check clean
.DEFAULT_GOAL := run

## run: build and launch the app in dev mode (tauri dev)
run: deps
	cd ain && bun run tauri dev

## release: build an optimised binary (no installer) and launch it
release: deps
	cd ain && bun run tauri build --no-bundle
	$(APP)

## deps: frontend packages, and on Windows the sherpa-onnx archive
deps: $(SHERPA_ARCHIVE)
	cd ain && bun install

ifdef SHERPA_ARCHIVE
$(SHERPA_ARCHIVE):
	bun ain/tools/sherpa-onnx-windows.ts
endif

## test: frontend and Rust tests
test: deps
	cd ain && bun run typecheck && bun run test
	cd ain/src-tauri && cargo test

## check: every pre-commit and pre-push hook, as CI runs them
check: deps
	prek run --all-files --hook-stage pre-push

## clean: remove build output
clean:
	cd ain/src-tauri && cargo clean
	cd ain && bun -e "require('fs').rmSync('dist', { recursive: true, force: true })"
