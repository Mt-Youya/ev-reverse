.PHONY: build test publish-status serve

build:
	cargo build --release --workspace

test:
	cargo test --workspace

publish-status:
	cargo run --release -p evmedia-publish -- r2-status

serve:
	cargo run --release -p evmedia-publish -- serve
