.PHONY: help check factory test-rust test-prop test-web wasm dev-server dev-web setup-check

help:
	@echo "Software Factory Targets:"
	@echo "  make factory      - Run deterministic boundary, schema, and feature-map checks"
	@echo "  make check        - Run factory checks + cargo check/clippy + web typecheck"
	@echo "  make test-rust    - Run Rust unit & property tests"
	@echo "  make wasm         - Build crates/canvas-wasm into web/pkg"
	@echo "  make dev-server   - Run multiplayer collab server"
	@echo "  make dev-web      - Run Vite web frontend"

setup-check:
	@python3 scripts/factory_check.py --check-toolchains

factory:
	@python3 scripts/factory_check.py

test-rust:
	cargo test --workspace

test-prop:
	cargo test -p verify-harness

lint-rust:
	cargo clippy --workspace --all-targets -- -D warnings

test-web:
	npm --prefix web run typecheck
	npm --prefix web run lint

wasm:
	wasm-pack build crates/canvas-wasm --target web --out-dir ../../web/pkg

check: factory lint-rust test-rust test-web

dev-server:
	cargo run -p collab-server

dev-web:
	npm --prefix web run dev
