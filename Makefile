.PHONY: all build package package-all install-local test test-core test-install test-e2e-linux test-e2e-tauri test-windows-cross test-playwright test-e2e-live test-e2e-all check-macos check-windows-arm64 clean

all: build test

build:
	npm run ui:build
	cargo build --workspace
	cargo build -p cite-track-desktop --features custom-protocol

package:
	./scripts/package-release.sh

package-all:
	./scripts/package-release.sh --with-windows-cross

install-local:
	./install.sh --from-source

test-core:
	cargo test --workspace

test-install:
	./scripts/package-release.sh
	./scripts/test-install-uninstall.sh

check-macos:
	rustup target add aarch64-apple-darwin
	CC_aarch64_apple_darwin=true AR_aarch64_apple_darwin=true cargo check -p cite-track-core -p cite-track-os -p cite-track-cli --target aarch64-apple-darwin

check-windows-arm64:
	rustup target add aarch64-pc-windows-msvc
	CC_aarch64_pc_windows_msvc=true AR_aarch64_pc_windows_msvc=true cargo check -p cite-track-core -p cite-track-os -p cite-track-cli --target aarch64-pc-windows-msvc

test-e2e-linux:
	./scripts/test-e2e-linux.sh

test-e2e-tauri:
	./scripts/test-e2e-tauri-desktop.sh

test-windows-cross:
	./scripts/test-windows-cross.sh

test-playwright:
	npx playwright test

test-e2e-live:
	./scripts/test-e2e-live-network.sh

test-e2e-all:
	./scripts/run-full-e2e.sh

test: test-core check-macos test-e2e-linux test-e2e-tauri test-playwright

clean:
	cargo clean
