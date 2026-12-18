# Ember starter kit: development workflow.
# Usage: `make` (help) or `make <target> [GAME=<name>] [CRATE=<name>]`

CARGO   ?= cargo
PYTHON  ?= python3
GAME    ?= moon-gate
ENGINE  := ember-core ember-macros ember-servers ember-render-macroquad ember-audio-macroquad \
           ember-input ember-scene ember-ui ember-assets ember-script ember-editor ember ember-player
PORT    ?= 8000
PROJECT ?= crates/ember-player/demo
ENGINE_FLAGS := $(addprefix -p ,$(ENGINE))

.DEFAULT_GOAL := help
.PHONY: help setup setup-wasi start editor afterglow edit-afterglow script-api build run run-release example ui-demo edit \
        test test-engine test-crate test-game check fmt fmt-check layers macroquad gates ci \
        doc web web-serve player player-web player-serve clean demo demo-record game-check export-players

## —— Help ———————————————————————————————————————————————————————————————
help: ## Show this help
	@awk 'BEGIN{FS=":.*## "} /^## ——/{sub(/^## /,"");printf "\n\033[1m%s\033[0m\n",$$0} /^[a-zA-Z_-]+:.*## /{printf "  \033[36m%-12s\033[0m %s\n",$$1,$$2}' $(MAKEFILE_LIST)
	@echo ""

## —— Setup ——————————————————————————————————————————————————————————————
setup: ## Install clippy, rustfmt and the wasm32 target
	rustup component add clippy rustfmt
	rustup target add wasm32-unknown-unknown

setup-wasi: ## Install the WASI SDK, for web builds of scripted games (~/.local)
	scripts/setup-wasi.sh

## —— Build & run ————————————————————————————————————————————————————————
build: ## Build everything
	$(CARGO) build --workspace

run: ## Play Moon Gate (or GAME=<crate>)
	$(CARGO) run -p $(GAME)

run-release: ## Play in release mode
	$(CARGO) run --release -p $(GAME)

example: ## The smallest Ember program (crates/ember/examples/hello_scene.rs)
	$(CARGO) run -p ember --example hello_scene

ui-demo: ## The UI demo (crates/ember/examples/ui_demo.rs)
	$(CARGO) run -p ember --example ui_demo

# Level 1-01 by default; another with GAME_SCENE=games/moon-gate/scenes/levels/2-01.escene
GAME_SCENE ?= $(firstword $(sort $(wildcard games/$(GAME)/scenes/levels/*.escene)) $(wildcard games/$(GAME)/scenes/*.escene))
edit: ## Open a level in the editor (F5 plays it)
	$(CARGO) run -p $(GAME) --example edit -- $(GAME_SCENE)

start: ## The editor's start screen: New Game…, Open Game…
	$(CARGO) run -p ember-editor

# A copy of the player demo, so saving never edits the original.
editor: ## Open the demo project in the editor
	@[ -d target/editor/demo ] || { mkdir -p target/editor && cp -R crates/ember-player/demo target/editor/demo; }
	$(CARGO) run -p ember-editor -- target/editor/demo

# The editor's demos: the Grand Tour from the start screen by default.
# The short one: make demo DEMO=demos/first-scene.luau DEMO_GAME=crates/ember-player/demo
DEMO      ?= demos/tour.luau
DEMO_GAME ?=
demo: ## Watch the editor make a game by itself (Space pauses, Esc stops): make demo [DEMO=demos/….luau] [DEMO_GAME=<folder>] [ARGS="--speed 1.5"]
	@$(CARGO) run -q --release -p ember-editor -- demo $(DEMO) $(DEMO_GAME) $(ARGS)

demo-record: ## The same, saved to target/demo: an mp4 with ffmpeg on the PATH, else PNG frames
	@$(CARGO) run -q --release -p ember-editor -- demo $(DEMO) $(DEMO_GAME) --record target/demo $(ARGS)

game-check: ## Find what is wrong in a game's files: make game-check PROJECT=games/afterglow
	@$(CARGO) run -q -p ember-editor -- check $(PROJECT)

export-players: ## Build the release editor with both players beside it, for File > Export (docs/guides/)
	$(CARGO) build --release -p ember-editor -p ember-player
	scripts/build-web.sh ember-player --crate-dir crates/ember-player --out target/release/web-player
	@echo ""
	@echo "Players ready. Start this editor to export: target/release/ember-editor"

afterglow: ## Play Afterglow (F1: dev panel; B in the hearth: the bench)
	$(CARGO) run --release -p ember-player -- games/afterglow

edit-afterglow: ## Open Afterglow in the editor (F5 plays it)
	$(CARGO) run --release -p ember-editor -- games/afterglow

## —— Tests ——————————————————————————————————————————————————————————————
test: ## Every test
	$(CARGO) test --workspace --no-fail-fast

test-engine: ## The engine crates' tests only
	$(CARGO) test $(ENGINE_FLAGS) --no-fail-fast

test-crate: ## One crate: make test-crate CRATE=ember-scene
	@test -n "$(CRATE)" || { echo "Missing CRATE=<name>. Crates: $(ENGINE)"; exit 1; }
	$(CARGO) test -p $(CRATE)

test-game: ## The game's tests
	$(CARGO) test -p $(GAME)

## —— Checks —————————————————————————————————————————————————————————————
check: ## Clippy, warnings as errors
	$(CARGO) clippy --workspace --all-targets -- -D warnings

fmt: ## Format the code
	$(CARGO) fmt --all

fmt-check: ## Fail if the code is not formatted
	$(CARGO) fmt --all -- --check

layers: ## Engine crates depend only on lower layers
	$(CARGO) run -q -p xtask -- check-layers

macroquad: ## Only the backend crates import macroquad
	$(CARGO) run -q -p xtask -- check-macroquad

gates: layers macroquad ## Both architecture checks

ci: fmt-check check gates test ## What CI runs

doc: ## Build and open the engine's API docs
	$(CARGO) doc --no-deps $(ENGINE_FLAGS) --open

script-api: ## Write the Luau API reference again (crates/ember-script/API.md)
	EMBER_BLESS=1 $(CARGO) test -q -p ember --features script --test script_api

## —— Web ————————————————————————————————————————————————————————————————
web: ## Build the game for the browser (games/<GAME>/dist/web)
	cd games/$(GAME) && ./tools/build-web.sh

web-serve: ## Serve the web build on http://localhost:$(PORT)
	cd games/$(GAME)/dist/web && $(PYTHON) -m http.server $(PORT)

player: ## Play a project folder with ember-player: make player PROJECT=<folder>
	$(CARGO) run -p ember-player -- $(PROJECT)

player-web: ## Build a project folder for the browser (target/player-web/<folder>)
	scripts/build-player-web.sh $(PROJECT)

player-serve: ## Serve that build on http://localhost:$(PORT)
	cd target/player-web/$(notdir $(PROJECT)) && $(PYTHON) -m http.server $(PORT)

clean: ## cargo clean
	$(CARGO) clean
