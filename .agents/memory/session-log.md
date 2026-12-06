# Session Log (append-only)

- **2026-12-06 (M0)**: Cloned `nus` (MIT) and `nus-companion` (Apache-2.0); wrote `docs/REFERENCE_ANALYSIS.md` and `docs/DECISIONS.md` (with Revision 1); scaffolded 5-crate Rust workspace + 3-window Vite TS frontend; ran 20-sentence `loqui-g2p` token spike; added `.github/workflows/ci.yml` + `release.yml` + `docs/MANUAL_CHECKS.md`; verified CI run `47603684359` green; created `.agents/` memory system.
- **2026-12-06 (M0-A3)**: Added `crates/ai/examples/g2p_spike.rs` (text normalizer + `loqui-g2p` + `ort` `load-dynamic` + Kokoro INT8); ran both CI jobs on `47606874348` (default 2m18s, all-features 8m39s, green); downloaded 20 WAVs to `spike-output/`; updated `ROADMAP.md` ledger for `M0-A1..M0-A8`.
