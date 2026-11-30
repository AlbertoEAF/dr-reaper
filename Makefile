.PHONY: build-debian12

build-debian12:
	podman run --rm \
		-v "$(CURDIR):/src:Z" \
		-w /src \
		rust:1-bookworm \
		cargo build --release --target-dir target/debian12

build: build-debian12
	cargo build --release
