#!/usr/bin/env bash
# Usage: ./mk test | clippy | run [args] | wasm | serve [port] | sh <command...>
#        ./mk fetch [site] | site DIR     PDP-8 software for web/media/ | the page for a web server
# Build output goes to $RUSTY8_TARGET (default: target/).
set -e
cd "$(dirname "$(readlink -f "$0")")"
if [ -z "$RUSTY8_IN_SHELL" ] && command -v guix >/dev/null; then
    export RUSTY8_IN_SHELL=1
    exec guix shell -m manifest.scm -- "$PWD/mk" "$@"
fi
export CARGO_TARGET_DIR="${RUSTY8_TARGET:-$PWD/target}"
export CARGO_HOME="${CARGO_HOME:-$CARGO_TARGET_DIR/cargo-home}"
export CC=gcc
cmd="$1"; shift || true
case "$cmd" in
    test)   cargo test --workspace "$@" ;;
    clippy) cargo clippy --workspace --all-targets "$@" ;;
    run)    cargo run --release -q -p rusty8-cli -- "$@" ;;
    wasm)
        if [ -z "$GUIX_ENVIRONMENT" ]; then # rustup target add wasm32-unknown-unknown
            cargo build --release -p rusty8-wasm --target wasm32-unknown-unknown "$@"
        else
        # Guix ships no wasm32 standard library, so build it from rust-src
        # (separate output of the package, hence the variable cargo uses for its own tests)
        __CARGO_TESTS_ONLY_SRC_ROOT="$(readlink -f "$GUIX_ENVIRONMENT/lib/rustlib/src/rust/library")" \
        RUSTC_BOOTSTRAP=1 CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_LINKER=wasm-ld \
            RUSTFLAGS="-Clinker-flavor=wasm-ld" \
            cargo build --release -p rusty8-wasm --target wasm32-unknown-unknown -Zbuild-std=std,panic_abort "$@"
        fi
        cp "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/rusty8_wasm.wasm" web/rusty8.wasm
        wasm-strip web/rusty8.wasm; wasm-validate web/rusty8.wasm
        ls -l web/rusty8.wasm ;;
    site)
        # only what may be published, not every download
        [ -f web/media/tss8/tss8_rf.dsk ] || { echo "first: ./mk fetch site"; exit 1; }
        [ -n "$1" ] && [ -f web/rusty8.wasm ] || { echo "usage: ./mk site DIR, after ./mk wasm"; exit 1; }
        mkdir -p "$1"
        git ls-files web | grep -v '^web/test/' | tar -cf - -T - web/rusty8.wasm web/media/{bundled.json,os8,simh-os8,tss8,dec} | tar -xf - -C "$1" --strip-components=1
        chmod -R a+rX "$1" # some archives have private files
        echo "$1: $(du -sh "$1" | cut -f1)" ;;
    serve)  exec python3 -m http.server --bind 127.0.0.1 -d web "${1:-8088}" ;;
    fetch)
        [ -z "$GUIX_ENVIRONMENT" ] && exec tools/media fetch "$@"
        exec guix shell curl nss-certs tar gzip unzip -- tools/media fetch "$@" ;;
    sh)     exec "$@" ;;
    *)      sed -n 2,4p mk; exit 1 ;;
esac
