# Save Land 3D — Pure Blood Core + Rune GPU Shell

Native, ultra-low-carbon 3D living-Earth client for **[save.land](https://save.land)**.

## Architecture Split
- **Web (`save.land`):** Ultra-low-carbon SSR quiz, Reality Tether dashboard, verified real-world reforestation receipts, Lotus v2 (`50% / 45% / 5%`) treasury ledger, and authoritative Cloudflare Workers + D1 API (`~15 KB` wire transfer per view).
- **Simulation Core (`blood-core/`):** Written in **Pure Blood (`0.0.27`)** — zero-RC deterministic simulation for **The Reality Tether (`20%` buffer, `3.0×` max cap)**, **Anti-Dominance Exponential Curves (`10 × 2.5^k`)**, **Cooperative Tier Gates**, **Multi-Strata Forestry Ecology**, and **`50/45/5` Atom-Conserving Splits**, exported over C11 ABI & WebAssembly.
- **3D GPU Shell (`rune-app/`):** **Rune (`anomalyco/rune` @ `3917a51a`, `wgpu`)** embedding a custom WGSL 3D WGS84 Biosphere Earth inside `rune::effect(GLOBE_SLOT)` linked directly to `libsave_land_core`, targeting **1. Windows (DX12) → 2. Linux (Vulkan, low-carbon) → 3. Web (WASM/WebGPU) → 4. iOS & Android**.

> **Security Boundary:** Cloudflare Workers (`https://save.land`) remains 100% authoritative for Lotus v2 payouts, Turnstile checks, D1 mutations, and TLS. The Rune shell communicates over hardened Rust `rustls` TLS (`ureq`) — never Blood's unaudited pre-alpha `std.crypto` / `tls`.

## Quick Start (Linux / macOS / Windows)

```bash
# 1. Install pinned Blood 0.0.27 toolchain
curl -fsSL https://blood-lang.org/install.sh | sh -s -- --version 0.0.27
export PATH="$HOME/.blood/bin:$PATH"

# 2. Verify Pure Blood core (11 unit + 1,000 property trials)
blood check && blood lint && blood test --show-output

# 3. Run Rune 3D app tests (Pure Blood FFI parity + UI + Headless GPU)
cd rune-app
cargo test

# 4. Launch interactive 3D Earth desktop window
cargo run --release

# 5. Or render headless verification PNG snapshots (no display server required)
cargo run -- --snap ../build/snaps/harmony.png --scene harmony --size 1280x800 --scale 1
cargo run -- --snap ../build/snaps/redline.png --scene redline --size 1280x800 --scale 1
```

## Code Signing & Releases
See [docs/SIGNING_AND_RELEASE.md](./docs/SIGNING_AND_RELEASE.md) for the `$0` Windows Microsoft Store `.msix` + SignPath Foundation OSS + Linux Sigstore provenance pipeline (with Apple macOS/iOS notarization handled separately via `rune bundle` env vars).

## Pinned Toolchains
See [PINNED_TOOLCHAINS.json](./PINNED_TOOLCHAINS.json) for pinned `anomalyco/blood` (`v0.0.27`) and `anomalyco/rune` (`3917a51a`) commits.
