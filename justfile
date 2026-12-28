set dotenv-load

# Default task
default: help

# Show available tasks
help:
    @just --list

# Check the project for errors
check:
    cargo check --target wasm32-wasip3

# Build the WebAssembly component
build flags="":
    cargo build --target wasm32-wasip3 {{flags}}

# Build the component in release mode
build-release: (build "--release")

# Build the release component and copy it to dist/
package: build-release
    @mkdir -p dist
    @cp target/wasm32-wasip3/release/newspenguin-rss-bot.wasm dist/newspenguin-rss-bot.wasm

# The .cwasm output is host- and Wasmtime-version-specific; regenerate it
# after upgrading Wasmtime or moving to another CPU.
#
# Precompile the release component into a Wasmtime `.cwasm` artifact.
cwasm: package
    @wasmtime compile -S p3 -o dist/newspenguin-rss-bot.cwasm dist/newspenguin-rss-bot.wasm

# Clean the build artifacts
clean:
    cargo clean

# Run the project
run flags="":
    @just build $(if echo "{{flags}}" | grep -q "\--release"; then echo "--release"; else echo ""; fi)
    @wasmtime run \
        -W component-model-async \
        -S p3 \
        -S http \
        -S cli-exit-with-code=y \
        -S inherit-network=y \
        -S allow-ip-name-lookup=y \
        -S inherit-env=y \
        ./target/wasm32-wasip3/$(if echo "{{flags}}" | grep -q "\--release"; then echo "release"; else echo "debug"; fi)/newspenguin-rss-bot.wasm \
        {{flags}}




# Run the project in release mode
run-release: (run "--release")

# Run the precompiled release component (must match the local Wasmtime version)
run-cwasm: cwasm
    @wasmtime run --allow-precompiled \
        -W component-model-async \
        -S p3 \
        -S http \
        -S cli-exit-with-code=y \
        -S inherit-network=y \
        -S allow-ip-name-lookup=y \
        -S inherit-env=y \
        dist/newspenguin-rss-bot.cwasm

# Delete Mastodon posts from the last 3 hours
cleanup-mastodon:
    @./delete_recent_posts.sh

# Export the Turso KV table to storage.json (local backup)
export-storage:
    @just build
    @wasmtime run \
        -W component-model-async \
        -S p3 \
        -S http \
        -S cli-exit-with-code=y \
        -S inherit-network=y \
        -S allow-ip-name-lookup=y \
        -S inherit-env=y \
        --dir=. \
        ./target/wasm32-wasip3/debug/newspenguin-rss-bot.wasm \
        --export-storage

# Tag and push a release; GitHub Actions builds and uploads the wasm + cwasm files.
# Usage: just release 0.0.1
release version:
    #!/usr/bin/env bash
    set -euo pipefail

    raw={{ quote(version) }}
    version="${raw#v}"
    if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$ ]]; then
      echo "error: expected a version like 0.0.1, got: ${raw}" >&2
      exit 1
    fi
    tag="v${version}"

    if [[ -n "$(git status --porcelain)" ]]; then
      echo "error: working tree is dirty; commit changes first" >&2
      exit 1
    fi

    if git rev-parse -q --verify "refs/tags/${tag}" >/dev/null; then
      echo "error: tag ${tag} already exists" >&2
      exit 1
    fi

    git tag -a "$tag" -m "$tag"
    git push origin "$tag"
    echo "Pushed ${tag}. GitHub Actions will publish the release:"
    echo "  https://github.com/lachuoi/newspenguin-rss-bot/releases/tag/${tag}"
