.PHONY: build build-default run test clippy desktop uninstall-desktop bundle-linux

build:
	cargo build --release --locked --features probe-rs --manifest-path desktop/Cargo.toml

build-default:
	cargo build --release --locked --manifest-path desktop/Cargo.toml

run:
	./desktop/run.sh

test:
	cargo test --locked --manifest-path desktop/Cargo.toml

clippy:
	cargo clippy --locked --manifest-path desktop/Cargo.toml --all-targets -- -D warnings

desktop:
	python3 desktop/install_desktop.py

uninstall-desktop:
	python3 desktop/install_desktop.py --uninstall

bundle-linux:
	bash desktop/package_linux.sh
