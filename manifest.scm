;; Toolchain: guix shell -m manifest.scm  (see ./mk)
(specifications->manifest
 '("rust" "rust:cargo" "rust:rust-src" "lld" "wabt" "simh" "gcc-toolchain" "node"))
