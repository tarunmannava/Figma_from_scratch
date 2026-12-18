.PHONY: help check factory prove test-rust test-prop test-web wasm dev-server dev-web setup-check install-hooks

help:
	@echo "Software Factory Targets:"
	@echo "  make factory       - Run deterministic boundary, schema, and feature-map checks"
	@echo "  make check         - Run fmt, clippy, and all per-feature factory gates (incl. Bombadil)"
	@echo "  make prove TASK=T0NN - Red/green proof: criteria tests fail without the change, pass with it"
	@echo "  make test-rust     - Run Rust unit & property tests"
	@echo "  make wasm          - Build crates/canvas-wasm into web/pkg"
	@echo "  make install-hooks - Enable .githooks/pre-push verification hook"
	@echo "  make dev-server    - Run multiplayer collab server"
	@echo "  make dev-web       - Run Vite web frontend"

setup-check:
	@python3 scripts/factory_check.py --check-toolchains

factory:
	@python3 scripts/factory_check.py

prove:
	@test -n "$(TASK)" || (echo "usage: make prove TASK=T0NN" && exit 2)
	python3 scripts/prove_task.py $(TASK)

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

check:
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings
	python3 -m unittest discover -s scripts/tests
	python3 scripts/factory_check.py --run-gates

install-hooks:
	chmod +x .githooks/pre-push
	git config core.hooksPath .githooks

dev-server:
	cargo run -p collab-server

dev-web:
	npm --prefix web run dev
