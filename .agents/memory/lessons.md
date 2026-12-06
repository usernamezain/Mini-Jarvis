# Lessons Learned (append-only)

- **2026-12-06 | `aws-lc-sys` build failed under `gnullvm`**: Local `.cargo/bin/clang.exe` shadowed `llvm-mingw` and missed `mm_malloc.h` when `ort` enabled `download-binaries` (`ureq` -> `aws-lc-rs`). | Always configure `ort` with `default-features = false, features = ["load-dynamic"]`.
- **2026-12-06 | `lto = true` stalled `lld` linking on `gnullvm`**: Full LTO on `mini-jarvis` took >13m locally. | Keep `lto = false` in `src-tauri/Cargo.toml` for fast dev/CI builds; evaluate LTO only in M9 release hardening.
