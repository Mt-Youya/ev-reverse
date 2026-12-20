.PHONY: check budget build test publish-status serve

check:
	cargo xtask check

budget:
	cargo xtask budget

build:
	cargo build --release --workspace

test:
	cargo test --workspace

publish-status:
	cargo run --release -p evmedia-publish -- r2-status

serve:
	cargo run --release -p evmedia-publish -- serve --port 8787
