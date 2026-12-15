# LuxuryGram Pure-Rust + GPUI Architecture & Verified Stack Specification

> **Deliverable Scope:** Authoritative stack selection, Cargo workspace architecture, multithreading/memory contract, and strict lint/quality plan for the full 100% Safe Rust (`#![forbid(unsafe_code)]`) + native GPUI rewrite of **LuxuryGram** in `./rust-app`.
> **Verification Toolchain:** `rustc 1.99.0 (b940084d7 2026-09-28)`, `cargo 1.99.0 (5f94df478 2026-08-27)`, `clippy 0.1.99`, `rustfmt 1.10.0-stable` (`x86_64-pc-windows-msvc`, located at `C:\Users\GofMan3\.rustup\toolchains\1.99.0-x86_64-pc-windows-msvc\bin`).
> **Product Identity Baseline:** `LuxuryVersionStr = "1.0.26"`, `LuxuryUpdateVersion = 1_000_026`, `AppVersion = 7_005_001` (`"7.5.1"`), license `GPL-3.0-only` (preserving upstream Telegram Desktop / AyuGram attribution per `AGENTS.md` and `VERSIONING.md`).
> **Inputs & Cross-References:** `rust-app/docs/AUDIT_FEATURES.md`, `rust-app/docs/GPUI_AND_THEME_SPEC.md`, and read-only audit of branch `luxurygram-rust` (`rust/Cargo.toml`, `rust/Cargo.lock`, `rust/docs/DECISIONS.md`, `rust/docs/GPUI-CUTOVER.md`, `rust/docs/research/storage-options.md`).

---

## 1. Executive Decision Summary

1. **GPUI Framework (`gpui-ce` vs `gpui` / `gpui-component`):**
   - **Selected:** `gpui-ce = "=0.3.0"` + `gpui_ce_platform = "=0.3.0"` + `gpui_ce_elements = "=0.3.0"` (aliased as `gpui` / `gpui_platform` in workspace Cargo).
   - **Rejected (`gpui = "0.3.0"` + `gpui-component = "1.0.0"`):** Empirically **fails to compile on stable Rust 1.99.0 Windows MSVC**. `gpui-component 1.0.0` (`default = ["gpui-pre"]`) requires `gpui = "=0.3.0"`, whose transitive proc-macro `gpui-macros v0.3.0` (`src/derive_inspector_reflection.rs:169`) invokes `line.trim_prefix(' ')`, triggering `error[E0658]: use of unstable library feature 'trim_prefix_suffix'` (`#142312`). `gpui_ce_macros v0.3.0` already replaced that call with stable `line.strip_prefix(' ').unwrap_or(&line)`.
2. **MTProto & Network Stack:**
   - **Selected:** `grammers-client 0.12.0` + `grammers-mtproto 0.12.0` + `grammers-mtsender 0.12.0` + `grammers-session 0.12.0` (`default-features = false`) + `grammers-tl-types 0.12.0` (Layer 233) + `grammers-crypto 0.12.0`, paired with `tokio 1.54.2`, `rustls 0.23.49` (`ring` provider — zero `aws-lc-rs`/NASM), `tokio-rustls 0.26.6`, and `tokio-tungstenite 0.29.0`.
   - **Critical feature guard:** `grammers-session` defaults to `sqlite-storage` (`libsql` C FFI). Setting `default-features = false, features = ["serde"]` disables `libsql` completely and lets `crates/storage` implement `grammers_session::Session` on top of pure-Rust encrypted `redb`.
3. **Pure-Rust Encrypted Storage & Search:**
   - **Primary ACID Store:** `redb 5.0.1` (pure Rust, crash-safe MVCC B-tree, zero C dependencies) + `chacha20poly1305 0.11.0` + `argon2 0.6.0` + `rkyv 0.8.18`.
   - **High-Scale Anti-Recall LSM Option:** `fjall 3.1.13` (`lz4`) + `zstd 0.14.5` (`zdict_builder`) kept behind `crates/storage` traits for 5M–31.8M-row `ayudata` archives (`rust-app/docs/research/storage-options.md`).
   - **Substring Search:** `tantivy 0.27.0` (`default-features = false, features = ["mmap", "lz4-compression", "zstd-compression"]`) using `NgramTokenizer(3, 3, false)` + `LowerCaser` (with Rayon/SoA fallback for 1–2 char queries). **Critical trap verified:** do not enable `tantivy`'s `stopwords` feature without `stemmer` (fails with `E0432: unresolved import super::Language`).
   - **Legacy Migration Only:** `rusqlite 0.44.0` (`default-features = false, features = ["bundled"]`) behind an optional `legacy-import` Cargo feature for read-only import of C++ `./tdata/ayudata.db` — zero SQLite at runtime.
4. **Toolchain & PGO Status:**
   - `rustc 1.99.0`, `cargo 1.99.0`, `clippy 0.1.99`, `rustfmt 1.10.0` are installed and working.
   - `llvm-profdata` is **not** currently present in the sysroot (`llvm-tools-preview` absent); Stage 4 defaults to fat LTO (`lto = "fat"`, `codegen-units = 1`, `panic = "abort"`) until `rustup component add llvm-tools-preview` is installed.

---

## 2. Empirical MSVC Verification & GPUI Crate Comparison

Throwaway `cargo check` harnesses were executed in `%TEMP%` against `rustc 1.99.0` (`x86_64-pc-windows-msvc`) and deleted immediately afterward to leave the repository clean:

| Probe | Target Stack | Outcome | Key Evidence |
|---|---|---|---|
| **Probe A** | `gpui-ce =0.3.0` + `gpui_ce_platform =0.3.0` + `gpui_ce_elements =0.3.0` + `grammers-* 0.12.0` + `tokio 1.54` + `tokio-rustls 0.26` + `tokio-tungstenite 0.29` + `redb 5.0` + `fjall 3.1` + `tantivy 0.27` + `zstd 0.14` + `lz4_flex 0.14` + `image 0.25` + `symphonia 0.5` + crypto/SoA crates | **PASS (`exit 0`, 4m 05s cold, 944 locked pkgs)** | Zero errors, zero unstable features; `gpui_ce_render` compiles WGSL shaders cleanly via `naga` for Direct3D 11 (`gpui_ce_windows 0.3.0`). |
| **Probe B** | `gpui =0.3.0` + `gpui_platform =0.3.0` + `gpui-component 1.0.0` | **FAIL (`exit 101`)** | Blocked at `gpui-macros v0.3.0/src/derive_inspector_reflection.rs:169`: `error[E0658]: use of unstable library feature 'trim_prefix_suffix'` (`line.trim_prefix(' ')`). Also pulls duplicate `windows` (`0.57` + `0.62`), `toml` (`0.8` + `1.2`), `html5ever` (`0.27` vs `grammers` `0.40`), `gpui-pre-macros` + `gpui-macros`, and `zed-scap`. |
| **Probe C (Run 1)** | `boa_engine 0.22` + `icu_casemap 2.4` | **FAIL (`exit 101`, resolver)** | `boa_parser v0.22.0` pins `icu_properties = "~2.3.0"`, conflicting with `icu_casemap 2.4.0` and `gpui-ce 0.3.0` (`icu_segmenter 2.4.0` -> `icu_properties ~2.4.0`). |
| **Probe C (Run 2)** | `gpui-ce =0.3.0` + `reqwest 0.13` (`rustls-no-provider`) + `symphonia 0.6` + `rodio 0.23` + `fancy-regex 0.21` + `regex 1.13` + `tray-icon 0.28` + `icu_casemap 2.4` + `unicode-normalization` + `unicode-segmentation` + `url 2.5` + `clap 4.6` + `toml 1.2` + `directories 6.0` + `open 5.4` + `rusqlite 0.44` + `proptest 1.12` + `rstest 0.29` + `criterion 0.8` + `divan 0.1` | **PASS (`exit 0`, 1m 51s, 561 locked pkgs)** | Clean compilation of all P1/P2, audio (`symphonia 0.6.1`, `rodio 0.23.0`), HTTP (`reqwest 0.13.5`), regex, tray, and test/bench dependencies alongside `gpui-ce =0.3.0`. |

### Why `gpui-ce` (`=0.3.0`) Wins Over `gpui` (`0.3.0`) / `gpui-component` (`1.0.0`)

| Criterion | `gpui-ce` `0.3.0` + `gpui_ce_elements` `0.3.0` | `gpui` `0.3.0` + `gpui-component` `1.0.0` |
|---|---|---|
| **Rust 1.99.0 MSVC Build** | **Compiles cleanly** (`strip_prefix` stable) | **Blocked** (`trim_prefix` nightly-only `#142312`) |
| **Chat List Virtualization** | `list()` with `ListAlignment::Bottom` + `FollowMode::Tail`, `uniform_list()` (`luxurygram-shell` proven at 152–424 µs/frame at 100k msgs) | Same `list.rs` core, unusable without patching `gpui-macros` |
| **Text Input / IME** | `gpui_ce_elements::editable_text` (`EditableTextState`, `text_input`, `text_area`, `EntityInputHandler`, UTF-16 IME, clipboard) | `gpui-component` pulls 40+ optional editor/LSP crates (`ropey =2.0.0-beta.1`, `markdown`, `lsp-types`, `schemars`, `smol`, `rust-i18n`) |
| **Windows Backend** | `gpui_ce_windows 0.3.0`: native D3D11 + DirectWrite + DirectComposition + `HasWindowHandle` + Snap Layouts (`WindowControlArea`) + `MicaAltBackdrop` + `RegisterDragDrop` + `prompt_for_paths` + system notifications | `gpui_platform_windows 0.3.0` (blocked behind `gpui-macros`) |
| **Repo Continuity** | Matches `luxurygram-rust` `Cargo.lock`, `ADR-003`, `ADR-008`, `MAPPING.md`, and `GPUI_AND_THEME_SPEC.md` | Requires rewriting shell baseline |

> **Lean UI Decision:** Depend on `gpui-ce = "=0.3.0"`, `gpui_ce_platform = "=0.3.0"`, and `gpui_ce_elements = "=0.3.0"` directly in `crates/ui`. Do **not** pull `gpui_ce_components` (`0.3.0`) or `gpui_ce_kit` (`0.3.0`), avoiding duplicate runtime/parser weight (`smol`, `lsp-types`, `schemars`, `markdown`, `tree-sitter`).

---

## 3. Verified `[workspace.dependencies]` & Feature Matrix

All versions below were verified against crates.io (`cargo search` / `cargo info`) and resolved on Windows x64 MSVC (`rustc 1.99.0`). Every crate uses `default-features = false` unless all defaults are strictly needed.

### 3.1 Complete Crate Specification

```toml
[workspace.dependencies]
# --- Internal Workspace Crates ---
luxurygram-domain = { path = "crates/domain" }
luxurygram-design-tokens = { path = "crates/design-tokens" }
luxurygram-zxcvbn-translit = { path = "crates/zxcvbn-translit" }
luxurygram-mtproto = { path = "crates/mtproto" }
luxurygram-storage = { path = "crates/storage" }
luxurygram-core = { path = "crates/core" }
luxurygram-ui = { path = "crates/ui" }

# --- Native GPUI Desktop UI (Pinned per ADR-008) ---
# Linux/FreeBSD adds ["wayland", "x11"] via target-specific Cargo dependency in crates/ui & crates/app.
# Windows binary (crates/app) enables ["windows-manifest"] on gpui if embedding app manifest via build script/resource.
gpui = { package = "gpui-ce", version = "=0.3.0", default-features = false, features = ["font-kit", "image-default-formats"] }
gpui_platform = { package = "gpui_ce_platform", version = "=0.3.0", default-features = false }
gpui_ce_elements = { version = "=0.3.0" }
raw-window-handle = "0.6"
tray-icon = { version = "0.28.0", default-features = false, features = ["muda-common-controls-v6"] }

# --- Pure-Rust MTProto & Telegram Protocol (Layer 233) ---
grammers-client = { version = "0.12.0", default-features = false, features = ["fs", "proxy", "markdown", "html", "parse_invite_link"] }
grammers-mtproto = "0.12.0"
grammers-mtsender = { version = "0.12.0", features = ["proxy"] }
grammers-session = { version = "0.12.0", default-features = false, features = ["serde"] }
grammers-tl-types = { version = "0.12.0", features = ["tl-api", "tl-mtproto", "impl-serde"] }
grammers-crypto = "0.12.0"

# --- Async Runtime, TLS, WebSocket, HTTP & Proxies ---
tokio = { version = "1.54.2", default-features = false, features = ["rt-multi-thread", "macros", "net", "sync", "time", "fs", "signal"] }
rustls = { version = "0.23.49", default-features = false, features = ["ring", "std", "tls12"] }
tokio-rustls = { version = "0.26.6", default-features = false, features = ["ring", "tls12"] }
tokio-tungstenite = { version = "0.29.0", default-features = false, features = ["connect", "rustls-tls-webpki-roots"] }
reqwest = { version = "0.13.5", default-features = false, features = ["rustls-no-provider", "charset", "http2", "json", "socks", "stream", "gzip", "zstd"] }
tokio-socks = "0.5.3"
hickory-resolver = "0.26.4"
url = "2.5.9"

# --- Pure-Rust Cryptography (Aligned with grammers-crypto 0.12.0 RustCrypto versions) ---
chacha20poly1305 = { version = "0.11.0", default-features = false, features = ["alloc", "getrandom", "zeroize"] }
argon2 = { version = "0.6.0", default-features = false, features = ["alloc", "password-hash", "zeroize"] }
blake3 = "1.8.9"
sha2 = "0.11.3"
aes = { version = "0.9.4", features = ["zeroize"] }
rsa = { version = "0.10.0", default-features = false, features = ["encoding", "pkcs1v15", "std"] }
num-bigint = "0.5.1"
zeroize = { version = "1.9.2", features = ["derive"] }

# --- Multithreading, Lock-Free Snapshots, Zero-Copy & SoA ---
rayon = "1.12.0"
flume = "0.12.0"
parking_lot = "0.13.0"
arc-swap = "1.9.5"
bytes = "1.12.2"
smallvec = "1.16.6"
compact_str = { version = "0.10.0", features = ["serde"] }
indexmap = "2.15.0"
foldhash = "0.2.0"
slotmap = "1.1.1"
memchr = "2.8.4"
aho-corasick = "1.1.5"
rkyv = { version = "0.8.18", default-features = false, features = ["std", "bytecheck"] }
mimalloc = "0.1.52"
tracing = "0.1.44"
tracing-subscriber = { version = "0.3.23", default-features = false, features = ["fmt", "env-filter", "ansi"] }
bitflags = "2.13.2"

# --- Pure-Rust Local Storage, Compression, Search, Text & Media ---
redb = "5.0.1"
fjall = { version = "3.1.13", default-features = false, features = ["lz4"] }
rusqlite = { version = "0.44.0", default-features = false, features = ["bundled"] } # Optional P1/P2 legacy-import only
zstd = { version = "0.14.5", default-features = false, features = ["arrays", "zdict_builder"] }
lz4_flex = { version = "0.14.2", default-features = false, features = ["std", "safe-encode", "safe-decode", "frame", "checked-decode"] }
tantivy = { version = "0.27.0", default-features = false, features = ["mmap", "lz4-compression", "zstd-compression"] }
image = { version = "0.25.10", default-features = false, features = ["png", "jpeg", "webp", "gif", "ico", "rayon"] }
symphonia = { version = "0.6.1", default-features = false, features = ["opt-simd", "id3v1", "id3v2", "mp3", "ogg", "vorbis", "aac", "flac", "wav", "isomp4"] }
rodio = { version = "0.23.0", default-features = false, features = ["playback", "recording"] }
qrcode = { version = "0.15.0", default-features = false }
regex = "1.13.2"
fancy-regex = "0.21.0"
unicode-normalization = "0.1.26"
unicode-segmentation = "1.14.0"
icu_casemap = "2.4.0"

# --- CLI, Config, Platform Integration, Errors & Serde ---
clap = { version = "4.6.10", features = ["derive"] }
toml = "1.2.3+spec-1.1.0"
directories = "6.0.0"
open = "5.4.5"
thiserror = "2.0.21"
anyhow = "1.0.105"
serde = { version = "1.0.230", features = ["derive", "rc"] }
serde_json = "1.0.157"

# --- Verification & Benchmarking ---
proptest = "1.12.0"
rstest = "0.29.1"
criterion = { version = "0.8.2", default-features = false, features = ["html_reports", "rayon"] }
divan = "0.1.21"
```

### 3.2 Critical Crate Caveats & Engineering Notes

1. **MTProto (`grammers-* 0.12.0`) Capabilities & Gaps Verified in Source:**
   - **Upstream hosting:** `Lonami/grammers` on GitHub is archived; active upstream is `https://codeberg.org/Lonami/grammers`. Schema is **Layer 233** (`grammers-tl-types 0.12.0`).
   - **Pure-Rust crypto:** `grammers-crypto` uses `aes 0.9.4`, `ctr 0.10.1`, `glass_pumpkin 2.0.0`, `hmac 0.13.0`, `pbkdf2 0.13.0`, `sha1 0.11.0`, `sha2 0.11.1`, `num-bigint 0.5` — zero OpenSSL or C crypto, matching our workspace RustCrypto versions without duplicates.
   - **Built-in vs raw TL coverage:** `grammers-client` directly provides phone/code/2FA SRP (`request_login_code`, `sign_in`, `check_password`), dialog/history/search iterators, chunked file upload/download, and `SenderPool` DC multiplexing. QR login (`auth.exportLoginToken` / `importLoginToken`), folders (`messages.getDialogFilters`), reactions, Ghost-safe `messages.getMessagesViews(increment=false)`, and `networkSpeedBoost` (`8 -> 16` DC sessions) are invoked cleanly via `Client::invoke` / `invoke_in_dc`.
   - **Transport gap in `grammers-mtsender`:** `grammers-mtsender::NetStream` (`src/net/tcp.rs`) supports only raw TCP and `socks5://`. **HTTP CONNECT**, **MTProto `dd`/`ee` fake-TLS proxies**, and **LuxuryGram's built-in WebSocket MTProto transport (`wss://kws{1..5|203}[-1].web.telegram.org/apiws`)** must be implemented in `crates/mtproto` by composing `grammers-mtproto`'s `Transport` / `Obfuscated` / `Intermediate` / `Abridged` state machines over `tokio-tungstenite` (`rustls` + mandatory SNI + pinned front `149.154.167.220:443`) and `tokio-rustls`.
2. **TLS Provider Hygiene (`ring` everywhere, zero `aws-lc-rs`):**
   - `rustls 0.24.0-dev.3` is prerelease; use stable `0.23.49`.
   - `tokio-tungstenite 0.30.0` targets the `0.24-dev` line; `0.29.0` pairs cleanly with `rustls 0.23.49`.
   - `reqwest 0.13.5` defaults to `aws-lc-rs` (pulling NASM/CMake headaches on Windows). Using `rustls-no-provider` and calling `rustls::crypto::ring::default_provider().install_default()` once at `crates/app` startup shares a single pure-Rust/asm `ring` provider across `reqwest`, `tokio-tungstenite`, and `tokio-rustls`.
3. **Storage & Search (`redb` vs `fjall` vs `tantivy`):**
   - `redb 5.0.1` (`#![forbid(unsafe_code)]`-compatible, pure Rust ACID B-tree) is the default P0/P1 engine for encrypted account sessions, settings vault, Watcher rolling logs (200-row cap), download ledger, and immediate anti-recall storage.
   - `fjall 3.1.13` (`#![deny(unsafe_code)]` LSM) + `zstd` (`0.14.5`, optionally `rust-backend` if zero-C is desired) serves as the plug-compatible high-volume archive backend for 5M–31.8M-row `ayudata` migrations once benchmarked under the H3 synthetic suite (`rust-app/docs/research/storage-options.md`).
   - `tantivy 0.27.0`: keep `default-features = false` without `stopwords` (or explicitly pair `stopwords` with `stemmer`). Use `NgramTokenizer(3, 3, false)` + `LowerCaser` + `messageId` fast field (`Order::Desc`) + LSM/B-tree exact verification, falling back to Rayon parallel substring scan (`icu_casemap` + `memchr`) for 1–2 char queries. Note on Windows: `memmap2` inside `tantivy` holds segment file locks while `IndexReader` searchers live — batch commits (e.g., 500 ms debounce) and manage `ReloadPolicy::Manual`.
4. **Regex & Zalgo Filtering:**
   - LuxuryGram's ICU regex filters support lookarounds/backreferences (`reversed`, `CASE_INSENSITIVE`, `MULTILINE`). Evaluate simple patterns via `regex 1.13.2` (guaranteed linear-time DFA) and backreference/lookaround patterns via `fancy-regex 0.21.0` with bounded backtrack limits and a per-message `25 ms` soft budget cached per `(filter_epoch, msg_id)`.
5. **P2 JavaScript Plugin Sandbox (`boa_engine` Isolation):**
   - Because `boa_engine 0.22.0` (`boa_parser`) pins `icu_properties ~2.3.0` while `gpui-ce 0.3.0` requires `icu_properties ~2.4.0`, the P2 JS plugin sandbox **must not** be added as a direct dependency of the main workspace Cargo graph until `boa_engine` updates to ICU4X 2.4. Instead, isolate P2 plugins in an out-of-process sandboxed worker binary (separate `Cargo.toml` / IPC over `rkyv` + length-prefixed pipe, which also strengthens the 64 MiB RAM / 250 ms CPU / crash-quarantine security boundary).
6. **Streamer Mode (`SetWindowDisplayAffinity`) Safe-Rust Boundary:**
   - Verified in source: `gpui-ce 0.3.0` and `gpui_ce_windows 0.3.0` expose `HasWindowHandle` (`Win32WindowHandle`), but do **not** currently wrap `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`.
   - All workspace crates enforce `unsafe_code = "forbid"`. Therefore either upstream/patch a safe `exclude_from_capture(bool)` method into `gpui_ce_windows`, or—if explicitly authorized by the maintainer per `luxury-rust` Section 8—isolate that single 25-line Win32 call in a dedicated `crates/win-capture-guard` boundary crate while keeping `unsafe_code = "forbid"` in every other crate.

---

## 4. Clean / Hexagonal Multi-Crate Workspace Layout (`./rust-app`)

### 4.1 Directory & Crate Topology

```text
rust-app/
├── Cargo.toml                         # [workspace], [workspace.dependencies], [workspace.lints], [profile.release/bench]
├── clippy.toml                        # max-fn-params-bools = 0, test allowances
├── AUDIT_AND_STACK.md                 # This document
├── MIGRATION_CHECKLIST.md             # Stage 2/3 feature & parity tracker
├── docs/
│   ├── AUDIT_FEATURES.md              # C++/Qt parity specification
│   └── GPUI_AND_THEME_SPEC.md         # GPUI-CE design system & layout spec
├── crates/
│   ├── domain/                        # Pure domain models, SoA layouts, newtypes, errors, port traits (0 I/O, 0 UI)
│   ├── design-tokens/                 # Safe Edition 2024 scalar/composite/palette tokens generated from .style/.palette
│   ├── zxcvbn-translit/               # Safe Edition 2024 Cyrillic/Latin passcode strength transliterator (no unsafe FFI)
│   ├── mtproto/                       # Adapter: grammers-* + WebSocket MTProto + proxy + DC failover + zero-copy framing
│   ├── storage/                       # Adapter: redb encrypted vault + fjall optional archive + tantivy FTS + blake3 cache + config
│   ├── core/                          # Engine: Tokio+Rayon actors, ArcSwap snapshots, Ghost/AntiRecall/Filters/Forward/MultiAccount
│   ├── ui/                            # Presentation: GPUI-CE 0.3.0 AAA 3-col + inspector shell, themes, composer, Control Center
│   ├── app/                           # Composition root: mimalloc, tracing, clap CLI, panic hook, ring init, core+UI bootstrap
│   └── xtask/                         # Dev/CI tooling: .style token/L10n codegen, PGO helper, release asset verification
├── benches/                           # Workspace-wide criterion & divan benchmarks (SoA timeline, filters, DB, scroll)
└── tests/                             # End-to-end integration, proptest invariants, and A/B parity suites
```

### 4.2 Strict Dependency Direction (Acyclic Invariant)

```text
                  ┌──────────────────────────────────┐
                  │            crates/app            │  (composition root, mimalloc, CLI, tracing)
                  └───────┬──────────┬───────┬───────┘
                          │          │       │
            ┌─────────────▼──┐   ┌───▼───────▼───┐
            │   crates/ui    │   │  crates/core  │  (zero UI deps; owns Tokio + Rayon + ArcSwap)
            └───────┬─────┬──┘   └───┬───────┬───┘
                    │     │          │       │
   ┌────────────────▼─┐   │   ┌──────▼───┐ ┌─▼─────────────┐
   │ design-tokens    │   │   │ mtproto  │ │   storage     │
   └──────────────────┘   │   └────┬─────┘ └──────┬────────┘
                          │        │              │
                        ┌─▼────────▼──────────────▼─┐
                        │       crates/domain       │  (0 I/O, 0 UI, #![forbid(unsafe_code)])
                        └───────────────────────────┘
```

### 4.3 Crate Responsibilities & Freeze Rules

1. **`crates/domain` (`luxurygram-domain`) — Freeze First:**
   - **Allowed deps:** `thiserror`, `bitflags`, `bytes`, `compact_str`, `smallvec`, `serde` (behind `serde` feature flag or core types). **Zero** `tokio`, `gpui`, `grammers-*`, `redb`, `std::fs`, or `std::net`.
   - **Contents:**
     - Validated newtypes (`AccountId`, `PeerId`, `FullMsgId { peer: PeerId, msg: i64 }`, `TopicId`, `DcId`, `SessionKeyId`).
     - Typed domain errors (`DomainError` with `thiserror`).
     - Pure message/dialog/folder models, UTF-8/UTF-16 safe cutting (`safe_cut_utf8`), entity spans, 15-min (`900 s`) grouping & date capsule rules, scroll-anchor `rekey` folding, tracking-param URL stripper (`utm_*`, `fbclid`, etc.), and `IsUnsafeExternalUrl` scheme blocker.
     - Immutable UI snapshot types (`UiSnapshot`, `DialogRowSnapshot`, `MessageRowSnapshot`, `ConnectionBadge`, `GhostStatus`, `TelemetrySnapshot`) and `CoreCommand` / `CoreEvent` channel enums.
     - Async/sync **Port Traits** (`TransportPort`, `SessionVaultPort`, `ArchiveRepository`, `SearchIndexPort`, `MediaCachePort`, `SettingsRepository`, `TranslatorPort`, `AudioEnginePort`, `ClockPort`).
2. **`crates/mtproto` (`luxurygram-mtproto`) — Author A:**
   - Implements `TransportPort` & account `MtprotoClient` over `grammers-client` / `grammers-mtproto` / `grammers-tl-types` (Layer 233).
   - Implements custom `WsMtprotoTransport` (`wss://kws{1..5|203}[-1].web.telegram.org/apiws`, `WsRouteTable` cooldown/fallback state machine), HTTP CONNECT, MTProto `dd`/`ee` fake-TLS proxy, DC failover, media cluster workers (`128 KiB` download / `32..512 KiB` upload, `8 -> 16` speed boost), and FloodWait/Power-Off handling.
3. **`crates/storage` (`luxurygram-storage`) — Author B:**
   - Implements `SessionVaultPort` (`grammers_session::Session` backed by Argon2id + ChaCha20-Poly1305 + `redb` ACID tables), `ArchiveRepository` (deleted/edited messages, Watcher `OnlineEvent`/`WatchEvent` capped at 200/peer, `PendingRevisions` atomic sync flag), `SearchIndexPort` (`tantivy` trigram + `LowerCaser`), `MediaCachePort` (`blake3` content-addressed disk store + `Watched Media` `v2_<session>_<dialog>_<msg>_<media>_<nonce>` `pending/`/`kept/`), `SettingsRepository` (atomic temp+rename `luxury_settings.json`, 4 MiB cap, 500 ms coalesce, `.broken` preservation), and optional `legacy-import` (`rusqlite` + `aes`-IGE `tdata` importer).
4. **`crates/core` (`luxurygram-core`) — Author C:**
   - Owns the multi-runtime execution topology (`Tokio` + `Rayon` + dedicated Storage Actor), bounded `flume` buses, `ArcSwap<UiSnapshot>` publisher, `zxcvbn-translit`, multi-account coordinator (up to 100/200 accounts), Auth state machine (QR/Phone/OTP/2FA SRP), Ghost Mode + `LuxuryWorker` 3s idle-stopping offline sender + story restoration, Anti-Recall & `PresenceTracker`, Regex/Zalgo/ShadowBan filter engine (Rayon parallel batching + `25 ms` budget), Intelligent/Custom Forwarding, Message Shot renderer (`image`), Translator (500-LRU + `reqwest`), FunStat cache, and `rodio`/`symphonia` audio controller.
5. **`crates/ui` (`luxurygram-ui`) — Author D:**
   - Depends ONLY on `domain`, `design-tokens`, `gpui`, `gpui_platform`, `gpui_ce_elements`, `raw-window-handle`, `tray-icon`, `qrcode`, `thiserror`, `tracing`. **Zero** `tokio`, `grammers-*`, `redb`, `reqwest`, or blocking I/O.
   - Implements `ThemeState` (`Obsidian Gold`, `Classic Dark`, `Tinted Blue`, `Daylight`, `.tdesktop-theme` parser), 38 px custom titlebar (`WindowControlArea`), `Ctrl+K` palette, 72 px folder/account rail, resizable `uniform_list` dialogs, `list()` (`Bottom`/`Tail`) chat feed, `EditableTextState` IME composer, 3-tab inspector drawer, QR/Phone auth onboarding, Control Center, and `Ctrl+Shift+P` live telemetry HUD.
6. **`crates/app` (`luxurygram`) — Composition Root:**
   - Sets `#[global_allocator] static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;`.
   - Installs `rustls::crypto::ring::default_provider()`, `tracing-subscriber` env-filter logger, `clap` CLI parser (`-workdir`, `-key`, `-ghost`, `-noplugins`, `-scale`, etc.), panic hook (writing crash diagnostics without leaking auth keys or chat transcripts), wires concrete adapters (`storage` + `mtproto` -> `core`), and runs `gpui_platform::application()`.

---

## 5. Multithreading, Zero-Copy & SoA Memory-Optimization Contract

### 5.1 Thread Topology & CPU Core Budgeting

Mirroring `Telegram/SourceFiles/core/core_threads.h` (`ComputeBudget`):
- Let $E$ be effective logical cores (`performance_cores + efficiency_cores / 2`, or total logical cores if topology unavailable).
- Always reserve **1 full core** for the GPUI UI foreground/render thread (`workers = max(1, E - 1)`).
- Partition background execution cleanly into **5 specialized domains**:

| Domain | Executor / Thread | Sizing Budget | Exclusive Ownership |
|---|---|---|---|
| **1. GPUI Foreground / Render** | GPUI main thread (`gpui_platform`) + D3D11 GPU thread | 1 dedicated P-core | `Entity<View>` layout, `div()`/`list()`/`uniform_list()`, IME input, reading `ArcSwap` snapshots, `cx.spawn` event pump. **Zero locks, zero I/O, zero CPU loops.** |
| **2. Async Network I/O** | `tokio::runtime::Runtime` (multi-thread) | `clamp((workers + 1) / 2, 2, 8)` threads | `grammers` `SenderPool` per account, DC connections, WebSocket MTProto, chunked uploads/downloads, HTTP translator/FunStat/WebApp loopback proxy. |
| **3. CPU Compute Pool** | `rayon::ThreadPool` | `workers` threads (`max(1, E - 1)`) | Image/WebP/thumbnail decoding (`image`), `zstd`/`lz4_flex`, Argon2id/ChaCha20, Regex/Zalgo filter batching, SoA search scans, Message Shot PNG export, `zxcvbn-translit`. |
| **4. Storage Writer Actor** | Dedicated OS thread (`std::thread::Builder`) | 1 sequential writer + concurrent `redb` read transactions | Serializes `redb` / `fjall` writes and `tantivy` batched commits (500 ms debounce), preventing write stalls or lock contention on Tokio/UI. |
| **5. Audio Output / Capture** | `rodio` / `cpal` WASAPI thread | Managed by OS audio driver | Gapless playback via `symphonia` + lock-free `rtrb` ring buffer for voice/round recording. |

### 5.2 Why No Locks Ever Block the GPUI Render Thread

1. **Wait-Free Snapshot Publishing (`arc-swap`):**
   - `crates/core` constructs immutable view snapshots (`Arc<UiSnapshot>`, `Arc<[DialogRowSnapshot]>`, `Arc<[MessageRowSnapshot]>`) whenever state changes and publishes via `ArcSwap::store(...)`.
   - The GPUI foreground thread calls `snapshot.load()` (lock-free atomic pointer load, zero mutex acquisition) and stores an `Arc` / `Rc` handle on the view entity.
   - **Direct fix for `luxurygram-rust` regression:** In `luxurygram-rust`, cloning a 100k-message `Vec` inside `render()` caused 240k allocations and `27.3 ms/frame`; passing `Arc<[MessageRowSnapshot]>` / `Rc<Vec<_>>` and slicing only visible rows inside `list()` / `uniform_list()` drops render time to **152–424 µs/frame** (< 8.3 ms 120 Hz budget).
2. **Push-Driven Async Event Pump (Zero Polling):**
   - UI -> Core dispatches `CoreCommand` through a bounded `flume::Sender<CoreCommand>` (`capacity = 256`, non-blocking `try_send` / async dispatch).
   - Core -> UI emits coalesced `CoreEvent` notifications over a bounded `flume::Sender<CoreEvent>` (`capacity = 1024`).
   - GPUI spawns a single foreground `cx.spawn(async move |app, cx| { while let Ok(ev) = event_rx.recv_async().await { ... } })` loop — waking immediately on core events instead of `luxurygram-rust`'s 33 ms timer poll.
3. **Never Hold `parking_lot::Mutex` Across UI or `.await`:**
   - `parking_lot::Mutex` / `RwLock` is confined strictly to short synchronous internal core caches (microsecond critical sections, never across `.await`, never invoked by GPUI `render()`).

### 5.3 SoA Message & Dialog Cache Layout

Inside `crates/core` (and mirrored into `crates/domain::soa`), hot message/dialog metadata is stored in **Structure-of-Arrays (SoA)** columns rather than heap-chasing `Vec<Box<Message>>`:

- **Hot Timeline Columns (`TimelineColumns`)** — contiguous cache-line aligned primitives for scanning, grouping, filtering, and pagination:
  - `msg_ids: Vec<i64>`
  - `peer_ids: Vec<i64>`
  - `topic_ids: Vec<i32>`
  - `dates: Vec<i32>` (for 900 s `ATTACH_SECONDS` and day-capsule sweeps)
  - `flags: Vec<MsgFlags>` (`u32` bitflags: outgoing, deleted, edited, silent, has_media, filtered)
  - `filter_epochs: Vec<u32>` (invalidated in `O(1)` when regex rules change)
  - `sender_slots: Vec<u32>` (`SlotMap` / interned sender index)
  - `payload_refs: Vec<u32>` (index into cold payload slab)
- **Cold Payload Columns (`ColdMessagePayloads`)** — touched only for visible rows or search matches:
  - `texts: Vec<CompactString>` (<= 24 bytes inline, zero heap alloc for short chats/captions)
  - `entities: Vec<SmallVec<[EntitySpan; 4]>>`
  - `reactions: Vec<SmallVec<[ReactionCount; 4]>>`
  - `media_bytes: Vec<Option<Bytes>>` (zero-copy refcounted buffer slices)
- **SIMD-Friendly Auto-Vectorization:** Sequential sweeps (`unread_count`, `date_group_masks`, `topic_filter`, `filter_epoch_dirty_scan`) iterate equal-length slices with `.chunks_exact(8)` / branchless predicates — zero `Box<dyn Trait>` inside inner loops.

### 5.4 Zero-Copy, Small-String & Backpressure Rules

| Primitive | Where Applied | Memory / Latency Guarantee |
|---|---|---|
| `bytes::Bytes` | MTProto inbound frames, downloaded file chunks, image thumbnails, `Arc<RenderImage>` pixel backing | `O(1)` refcounted slicing from network frame to UI GPU upload without `memcpy`. |
| `compact_str::CompactString` | Dialog titles, `@usernames`, formatted timestamps (`14:22:05`), `deletedMark`/`editedMark`, folder names, badges | Inline 24-byte stack storage eliminates ~70% of small-string heap allocations under `mimalloc`. |
| `smallvec::SmallVec<[T; 4]>` | Message entities, reaction chips, staged attachments, pending `rekeys` | Stack-allocated for 95% of messages without secondary heap vectors. |
| `rkyv::Archived<T>` | Serialized message/watcher records in `redb`/`fjall` after `zstd`/`lz4_flex` decompression | Validated (`bytecheck`) zero-copy field access without constructing temporary heap `String`/`Vec` trees during DB scans. |
| `foldhash::HashMap` / `IndexMap` | Trusted internal `(PeerId, MsgId)` & sender lookup tables | Fast non-cryptographic hashing for internal IDs while preserving deterministic iteration order in `IndexMap`. |
| **Bounded Channels** | `cmd_tx(256)`, `event_tx(1024)`, `storage_tx(4096)`, `dl_chunks(16..32 per DC)` | Enforces natural backpressure: fast scroll cancels stale `Task`s; fast MTProto sync coalesces UI invalidations at frame boundaries (<= 120 Hz) rather than flooding GPUI with 10,000 intermediate redraws. |

---

## 6. Exact `[workspace.lints]` & `clippy.toml` Enforcement Plan

Derived directly from `C:\Users\GofMan3\.gemini\config\skills\luxury-rust\assets\lints\lints.toml` and `clippy.toml`, adapted for `[workspace.lints]` with `edition = "2024"`, `rust-version = "1.85"` (verified toolchain `1.99.0`). Every member crate **must** include `[lints] workspace = true` in its `Cargo.toml`.

### 6.1 Root `Cargo.toml` (`[workspace.package]`, `[profile.*]`, `[workspace.lints]`)

```toml
[workspace]
resolver = "3"
members = [
  "crates/domain",
  "crates/design-tokens",
  "crates/zxcvbn-translit",
  "crates/mtproto",
  "crates/storage",
  "crates/core",
  "crates/ui",
  "crates/app",
  "crates/xtask",
]

[workspace.package]
version = "1.0.26"
edition = "2024"
rust-version = "1.85"
license = "GPL-3.0-only"
publish = false

[profile.release]
opt-level = 3
lto = "fat"
codegen-units = 1
strip = true
panic = "abort"

[profile.bench]
inherits = "release"
debug = true
strip = false

[workspace.lints.rust]
unsafe_code = "forbid"
unsafe_op_in_unsafe_fn = "warn"
missing_debug_implementations = "warn"
missing_docs = "warn"
unreachable_pub = "warn"
rust_2018_idioms = { level = "warn", priority = -1 }

[workspace.lints.clippy]
all = { level = "warn", priority = -1 }
pedantic = { level = "warn", priority = -1 }

# Error discipline: zero bare unwrap, zero panic in Result-returning fns.
unwrap_used = "warn"
expect_used = "allow"
panic_in_result_fn = "warn"
missing_panics_doc = "warn"
missing_errors_doc = "warn"
missing_assert_message = "warn"

# Suppressions must state why and expire when resolved.
allow_attributes = "warn"
allow_attributes_without_reason = "warn"

# Safety guards if an explicit boundary crate is ever authorized.
undocumented_unsafe_blocks = "warn"
multiple_unsafe_ops_per_block = "warn"

# API & ownership hygiene.
fn_params_excessive_bools = "warn"
struct_excessive_bools = "warn"
clone_on_ref_ptr = "warn"
redundant_clone = "warn"
rc_buffer = "warn"
exhaustive_enums = "warn"
string_add = "warn"
wildcard_imports = "warn"

# Zero stubs / debug leftovers.
dbg_macro = "warn"
todo = "warn"
print_stdout = "warn"
print_stderr = "warn"

# Numeric loss guards.
as_conversions = "warn"
cast_possible_truncation = "warn"
cast_sign_loss = "warn"

# Practical pedantic overrides aligned with luxury-rust.
module_name_repetitions = "allow"
must_use_candidate = "allow"
module_inception = "allow"
enum_glob_use = "allow"
```

### 6.2 Workspace Root `clippy.toml`

```toml
# Flag any function with even one bool parameter: prefer two-variant enums or split methods.
max-fn-params-bools = 0

# Permit unwrap() and stdout printing inside #[cfg(test)] suites only.
allow-unwrap-in-tests = true
allow-print-in-tests = true
```

### 6.3 Practical Lint Compliance Rules for Workspace Authors

1. **Zero Stubs Policy:** `clippy::todo = "warn"` combined with `-D warnings` rejects `todo!()` and `unimplemented!()`. Unimplemented P1/P2 features must not leave hollow no-op click handlers behind visible buttons; render only wired actions or explicit typed `UnsupportedInTier` responses tracked in `MIGRATION_CHECKLIST.md`.
2. **Bool Parameters (`max-fn-params-bools = 0`):** Every public/private function taking a boolean flag (`set_ghost(true)`, `mark_read(false)`) triggers `fn_params_excessive_bools`. Replace with expressive two-variant enums (`GhostToggle::Enable | Disable`, `ReadReceipt::Skip | Emit`, `ForwardAttribution::PreserveAuthor | StripAuthor`).
3. **Settings & State Structs (`struct_excessive_bools`):** `LuxurySettings` has >30 boolean toggles; store feature flag groups via `bitflags` (`GhostFlags`, `ComposerVisibility`, `PrivacyToggles`) or sub-structs with <= 3 bools + enums so `struct_excessive_bools` stays green without suppressions.
4. **Exhaustive Enums (`clippy::exhaustive_enums`):** Mark library/domain enums (`DomainError`, `StorageError`, `MtprotoError`, `CoreEvent`) `#[non_exhaustive]`. For closed internal protocol enums where exhaustive matching across workspace crates is intentional, annotate cleanly with `#[expect(clippy::exhaustive_enums, reason = "closed internal command dispatch across core and ui")]`.
5. **Binary CLI Output (`crates/app`, `crates/xtask`):** Libraries use `tracing` exclusively (`print_stdout`/`print_stderr` stay forbidden). In `crates/app` / `crates/xtask` CLI entrypoints, write explicitly to `std::io::stdout()` / `clap` or apply a single item-level `#[expect(clippy::print_stdout, reason = "CLI version/help output")]`.
6. **Mandatory Pre-Commit & CI Gate (Zero Warnings Allowed):**
   ```powershell
   $env:PATH = "C:\Users\GofMan3\.rustup\toolchains\1.99.0-x86_64-pc-windows-msvc\bin;$env:PATH"
   cargo fmt --check
   cargo clippy --workspace --all-targets --all-features -- -D warnings
   cargo test --workspace
   cargo doc --workspace --no-deps
   ```
   Never place `#![deny(warnings)]` in `.rs` source files; enforce `-D warnings` via Cargo/CI flags only.
