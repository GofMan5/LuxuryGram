# LuxuryGram Rust + GPUI Rewrite — Final Engineering Report

## Executive Summary

The Rust + GPUI rewrite of **LuxuryGram Desktop (`v0.0.1`)** inside `d:\Projects\LuxuryGram\rust-app` cleanly passes all source hygiene, formatting, strict lint (`-D warnings`), documentation, asset/token/localization parity, unit/integration, and release `--headless-smoke` verification gates across **11 crates**, **`207` `.rs` files**, and **`76,610` lines of code**. Ten crates strictly enforce `#![forbid(unsafe_code)]`, while `crates/win-capture-guard` provides the sole audited, `// SAFETY:`-documented Win32 `SetWindowDisplayAffinity` boundary for OS-level Streamer Mode capture protection.

- **Clean Workspace Verification (`rustc 1.99.0`, `CARGO_INCREMENTAL=0`, clean `target\debug` before `--release`):**
  - `xtask verify`: **11 crates, 207 files, 0 violations**, `0` clippy/doc warnings, **`179 passed, 0 failed, 0 ignored`** (`--workspace`), `0` stale `1.0.26` matches across `208` checked files (`Cargo.toml` + `207` `.rs` files).
  - `cargo test --workspace --all-features`: **`180 passed, 0 failed, 0 ignored`** (including optional `legacy-import`).
- **Release Binary (`--release`, fat LTO + `codegen-units = 1` + `panic = "abort"`):**
  - Path: `d:\Projects\LuxuryGram\rust-app\target\release\luxurygram.exe`
  - Size: **`38,615,552` bytes** (`36.83 MiB`)
  - SHA-256: `88EFDB704AEFC0B5C1BAEF105A20CA56BD1E724208C1F23A9C9BFCAAF9D1DEE0`
  - Verified live `--version` (`luxurygram 0.0.1`) and `--headless-smoke` (`exit 0`, `version: "0.0.1"`, `start_mode: "live"`, `snapshot_generation: 2`, `dialog_count: 0`, `127` embedded catalog entries + `6` bundled TTF fonts, `icon_dimensions: [256, 256]`, `icon_bytes: 128880`, `brand_clean: true`).

---

## Workspace Architecture & Crate Inventory

The workspace maintains a strict Clean/Hexagonal boundary: pure models, `SoA` timeline columns, and `dyn`-safe async port traits reside in `crates/domain`; `MTProto`/network and pure-Rust 1:1 `tdesktop` `tdata/` (`AES-256-IGE`/`TDF$`/`PBKDF2`) + `redb`/`Tantivy` encrypted persistence adapters live in `crates/mtproto` and `crates/storage`; `crates/core` orchestrates executors and snapshots; `crates/ui` renders GPUI views with bundled `Open Sans` + `Vazirmatn UI NL` fonts (`GPUI_FIELD_HISTORY.md` + `AGENTS.md` capture proven GPUI patterns for the `luxury-rust` skill); `crates/win-capture-guard` isolates OS window capture affinity; and `crates/app` composes all adapters, `cWorkingDir()` portable `tdata/` resolution, `127` compiled-in assets, CLI switches, and panic sanitization.

| Crate | Package Name | `.rs` Files | Lines | Tests Passed | Responsibility & Key Wave 5–13 Surfaces |
|---|---|---:|---:|---:|---|
| `crates/domain` | `luxurygram-domain` | 11 | 4,242 | 19 | Pure newtypes, `config.rs` (`LUXURY_PRODUCT_NAME`, `LUXURY_PRODUCT_VERSION = "0.0.1"`), `LuxurySettings` (`ClassicDark` default, `accent_override_rgb`, `avatar_corners = 23`, `ShowPeerIdMode::Hidden`), `DomainError::{Protocol, Transport}`, `GhostConfig`, `SoA` `TimelineColumns`, tracking/URL safety, `features.rs`, `DialogFilterFlags`, `DialogRowFlags`, `RestoredSessionInfo`, `TransportPort` (incl. `restore_sessions`) |
| `crates/design-tokens` | `luxurygram-design-tokens` | 1 | 1,075 | 3 | 51 scalar UI tokens (`luxury*.style`), 8-color peer palette, 4 curated theme palettes (`Classic Dark`, `Obsidian Gold`, `Tinted Blue`, `Daylight`), WCAG contrast checks |
| `crates/zxcvbn-translit` | `luxurygram-zxcvbn-translit` | 1 | 495 | 13 | Pure-Rust Cyrillic/Latin dictionary transliterator & strict UTF-8 decoder (zero C++ FFI) |
| `crates/l10n` | `luxurygram-l10n` | 11 | 3,025 | 7 | `318` `LangKey` variants (100% EN+RU), East Slavic CLDR pluralizer, parameterized formatters, `sanitize_branding` |
| `crates/mtproto` | `luxurygram-mtproto` | 13 | 10,533 | 32 | Layer 233 `grammers-client`/`grammers-mtsender`/`grammers-mtproto` (`libsql` disabled, `transport::Full::new()`), open credentials fallback (`611_335`), `LUXURY_PRODUCT_VERSION` (`"0.0.1"`) re-exported from `luxurygram-domain`, `tdesktop` `initConnection` (`7.5.1 x64`), `session_vault_codec.rs`, `finalize_login`, `TransportPort::restore_sessions`, `WsRouteTable`, SOCKS5/HTTP/`dd`/`ee` fake-TLS, `vmess://`/`vless://` loopback bridge |
| `crates/storage` | `luxurygram-storage` | 17 | 7,163 | 21 / 22 (`--all-features`) | Pure-Rust 1:1 `tdesktop` `tdata/` encrypted vault (`TdesktopSessionVault`: `key_datas`, `D877F783D5D3EF8Cs` `dbiMtpAuthorization`, encrypted `session_state.dat`, passcode unlock, multi-account `data`/`data#2`, bare C++ `tdata/` import synthesis, zero `vault.key`/`vault.redb`), dual-synced `tdata/settingss` + atomic `luxury_settings.json`, `RedbSessionVault`, `RedbArchiveRepository` (`rkyv` + `LZ4`), `TantivySearchIndex`, `DiskMediaCache` (`blake3`), `--features legacy-import` (`ayudata.db`) |
| `crates/core` | `luxurygram-core` | 58 | 19,764 | 44 | `ComputeBudget` executors, `CoreEngine`, live `restore_live_sessions` auto-booting persisted accounts into `AuthState::Authorized`, persisting `accent_override_rgb`/QuickSettings/Proxy prefs, `--preview` boot, Ru locale auto-detect, `TransportUpdate` loop, Ghost + `LuxuryWorker`, Anti-Recall + Watcher + `PresenceTracker`, `FilterEngine` + Zalgo + `ShadowBanSet`, `ForwardPlanner` + Message Shot PNG, `DownloadsManager`, `PlayerController`, `MultiTranslator`, `FunStatClient`, loopback DPI `webapp_proxy`, `RodioSymphoniaAudio` |
| `crates/ui` | `luxurygram-ui` | 80 | 23,937 | 15 | GPUI-CE `0.3.0` shell (`ClassicDark` Night default, `0.0.1` across UI), bundled `tdesktop` TTF fonts (`Open Sans` + `Vazirmatn UI NL` + `Segoe UI` + `Segoe UI Emoji` before `Segoe UI Symbol` + 8 Rare Unicode fallbacks + `luxury_mono_font`), single `180x180` `gpui::canvas` QR inside `204x204` (`rounded-8px`) white frame w/ `12px` quiet border + rounded 3-layer finder eyes + `44x44` `#40A7E3` `intro_qr_plane` badge, `440px` step layout + `DOWN_ARROW` country picker, Modern Two-Pane `820x600` Settings Hub (`QuickSettingsSection` w/ `220px` `sleek_sidebar_nav_row`, `[Русский]/[English]` & `[100%|110%|125%|150%]` pills, `compact_toggle_knob` switches, 4 theme cards + accent swatches, 3 transport cards, Ghost/Anti-Recall/Streamer toggles, `tdata/` + `About v0.0.1`) & upgraded `ControlCenter`, `68px` rail + `main_menu`, `dialogs_row`, `46px` composer, `97` UI + `12` app icons, `MicaAltBackdrop`, 6 visual modals |
| `crates/win-capture-guard` | `luxurygram-win-capture-guard` | 1 | 253 | 2 | Isolated Win32 `SetWindowDisplayAffinity` (`WDA_EXCLUDEFROMCAPTURE` -> `WDA_MONITOR` fallback on `ERROR_INVALID_PARAMETER`, `WDA_NONE`) crate with 1 audited `unsafe` block + `#[cfg(windows)]` gated error test import & safe non-Windows no-op |
| `crates/app` | `luxurygram` | 7 | 2,212 | 11 | `mimalloc`, `rustls::crypto::ring`, `tracing_subscriber` + redacting panic hook, `clap` CLI (`0.0.1`), Windows portable `cWorkingDir()` parity (`<exe_dir>\tdata\` when writable, fallback `%APPDATA%\LuxuryGram Desktop\tdata`), `TdesktopSessionVault` wiring (zero `vault.key`/`vault.redb`), `register_bundled_fonts(cx)` before `open_window`, `127` embedded icons/brand assets via `asset_catalog.rs`, Win32 Streamer guard wiring |
| `crates/xtask` | `xtask` | 7 | 3,911 | 12 | Source hygiene scanner (enforcing `#![forbid(unsafe_code)]` on 10 crates + single-block `win-capture-guard` rule), `sync-assets` (`128` manifest-verified entries incl. `intro_qr_plane.png` + `manifest.toml`), `check-parity`, `verify`, `pgo-build` |
| **Total** | **11 crates** | **207** | **76,610** | **179 / 180** | **Zero warnings (`-D warnings`), zero scanner violations, zero ignored/failed tests** |

---

## Multithreading & `SoA` Memory Architecture

1. **CPU-Aware `ComputeBudget` (`crates/core/src/runtime.rs`):** Reserves 1 logical CPU for the GPUI UI foreground thread (`workers = max(1, effective - 1)`), sizes Tokio async I/O workers (`clamp((workers + 1) / 2, 2, 8)`), Rayon CPU workers (`workers`), and a coalesced `StorageWriterActor` thread for non-blocking ACID `redb` writes.
2. **Lock-Free Read Path (`ArcSwap<UiSnapshot>`) & Bounded Queues (`flume`):** `LuxuryGramShell::render()` reads immutable snapshots lock-free without awaiting Tokio or blocking on disk/network I/O, while mutations dispatch over bounded `flume` buses (`CoreCommand` -> `CoreEngine` -> `CoreEvent`).
3. **Structure-of-Arrays (`SoA`) Timeline (`crates/domain/src/kernels.rs`):** Splits compact hot scroll/grouping columns (`TimelineColumns`) from `ColdMessagePayloads` (texts, entities, reactions, `MediaMeta`) so 100k-message grouping and `fold_rekey_anchor` remain cache-local.

---

## Observed Wave 13 Verification Results (Clean `target\debug` Before `--release`)

Executed sequentially in `d:\Projects\LuxuryGram\rust-app` (`rustc 1.99.0`, `CARGO_INCREMENTAL=0`) with CI automation configured in `d:\Projects\LuxuryGram\.github\workflows\rust.yml`:

| Check / Artifact | Configuration / Command | Observed Result |
|---|---|---|
| Asset, Token & L10n Parity | `cargo run -p xtask -- check-parity` | **PASS** — `4 theme presets, 8 peer colors, 318 EN+RU l10n keys, 12 app icons, 6 brand assets, 97 UI icons` |
| Workspace Hygiene, Lint, Tests, Docs | `cargo run -p xtask -- verify` | **PASS** — `11 crates, 207 files, 0 violations`, `fmt --check` OK, `clippy --all-targets --all-features -- -D warnings` OK, `cargo test --workspace` **`179 passed, 0 failed, 0 ignored`**, `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` OK |
| Full Feature Test Matrix | `cargo test --workspace --all-features` | **PASS** — **`180 passed, 0 failed, 0 ignored`** |
| Release Fat-LTO Build | `cargo build --release -p luxurygram` | **PASS** (`7m 45s`) — `target\release\luxurygram.exe` (`38,615,552` bytes / `36.83 MiB`), SHA-256 `88EFDB704AEFC0B5C1BAEF105A20CA56BD1E724208C1F23A9C9BFCAAF9D1DEE0` |
| Release Version | `.\target\release\luxurygram.exe --version` | **PASS** (`exit 0`) — `luxurygram 0.0.1` |
| Release Headless Smoke (Live) | `.\target\release\luxurygram.exe --headless-smoke` | **PASS** (`exit 0`) — `version: "0.0.1"`, `start_mode: "live"`, `snapshot_generation: 2`, `dialog_count: 0`, `icon_dimensions: [256, 256]`, `icon_bytes: 128880`, `brand_clean: true` |

---

## Observed Criterion Benchmarks (Baseline Kernel & Storage Runs)

### 1. Storage 100k-Row Hot Paths (`crates/storage/benches/storage_100k.rs`)
Observed directly via `cargo bench -p luxurygram-storage --bench storage_100k` (`[profile.bench]` fat LTO, `#30`; note Wave 5B added `StoredMediaMeta` to `codec.rs` after this bench run):

| Benchmark Case | Median (`p50`) | Mean |
|---|---:|---:|
| `archive_100k_paginated_topic_fallback` | `43.599 us` | `43.946 us` |
| `tantivy_100k_en_trigram_search` | `1.642 ms` (`1,642.1 us`) | `1.666 ms` (`1,666.2 us`) |
| `tantivy_100k_ru_trigram_search` | `1.784 ms` (`1,784.1 us`) | `1.789 ms` (`1,789.3 us`) |
| `tantivy_100k_2char_rayon_fallback` | `2.423 ms` (`2,423.0 us`) | `2.418 ms` (`2,418.3 us`) |
| `watcher_200_cap_pruning_append` | `1.420 ms` (`1,420.1 us`) | `1.477 ms` (`1,477.4 us`) |
| `vault_chacha20_session_save_load` | `1.346 ms` (`1,345.9 us`) | `1.353 ms` (`1,352.9 us`) |
| `vault_argon2id_open_and_decrypt_roundtrip` | `28.03 ms` (`28,027.8 us`) | `28.02 ms` (`28,022.0 us`) |

### 2. Core Hot-Path Kernels (`crates/core/benches/core_hotpaths.rs`)
Observed and reported by `@core-engine` (`#46` prior to Wave 5B `engine*` extensions):

| Benchmark Case | Median (`p50`) | Throughput |
|---|---:|---:|
| `soa_100k_apply_grouping_columns` | `832.58 us` | `120.11 Melem/s` |
| `soa_100k_apply_rekeys_and_anchor_fold` | `48.544 ms` | `2.0600 Melem/s` |
| `filter_engine_rayon_4k_batch` | `644.09 us` | `6.2103 Melem/s` |
| `ghost_scheduling_10k_batch` | `36.544 us` | `273.64 Melem/s` |
| `message_shot_png_render` | `2.9362 ms` | `340.57 elem/s` |

---

## Release Binary & Run Guide

- **Executable:** `d:\Projects\LuxuryGram\rust-app\target\release\luxurygram.exe` (`38,615,552` bytes, SHA-256 `88EFDB704AEFC0B5C1BAEF105A20CA56BD1E724208C1F23A9C9BFCAAF9D1DEE0`).
- **Interactive Preview Launch (renders full 6-dialog workspace, all modals, icons & Rare Unicode samples without login):**
  ```powershell
  .\target\release\luxurygram.exe --preview -scale 125
  ```
- **Headless Smoke Verification:**
  ```powershell
  .\target\release\luxurygram.exe --headless-smoke
  .\target\release\luxurygram.exe --preview -ghost -scale 125 --headless-smoke
  ```
- **Supported CLI Flags:** `-workdir <DIR>`, `-key <NAME>`, `-ghost`, `-noplugins`, `-scale <50..=300>`, `-preview`, `-headless-smoke`, `--help`, `--version`.
- **Optional 3-Step LLVM PGO:** Run `rustup component add llvm-tools-preview`, then `cargo run -p xtask -- pgo-build -p luxurygram --workload-bin .\target\release\luxurygram.exe --workload-arg --preview --workload-arg --headless-smoke`.

---

## Honest Scope & Unverified Runtime Surfaces

1. **Live Telegram Server & FunStat Network Calls:** All `TransportPort` methods (`export_qr_login`, `poll_qr_login`, `request_login_code`, `verify_auth_code`, `verify_2fa_password`, `import_bot_token`, `restore_sessions`, `subscribe_updates`, `fetch_dialogs`, `fetch_folders`, `fetch_history_page`, `send_text_message`, `send_media_file`, `edit_message`, `delete_messages`, `forward_messages`, `mark_history_read`, `download_media_file`, `fetch_peer_avatar`, `set_offline_status`, `set_receive_only_mode`, `probe_dc_rtt_ms`, etc.) and `FunStatClient` endpoints are implemented in `crates/mtproto` / `crates/core` and tested offline against unit/mock contracts, but **no live Telegram DC session or external FunStat/proxy tunnel executed in this offline environment**.
2. **Interactive Desktop GPU Window Session:** `gpui::TestApp` checks, asset compilation, and `win-capture-guard` wiring passed (`179/179`, `180/180` `--all-features`), and `--headless-smoke` booted cleanly on the release binary, while **interactive desktop window rendering (Mica Alt visual appearance, live mouse/IME input, and live `SetWindowDisplayAffinity` screen-capture test) was not visually inspected interactively** in Wave 13.
3. **Remote GitHub Actions CI & Remaining Deferred Surfaces:**
   - `.github/workflows/rust.yml` was authored & verified locally against equivalent Windows Cargo steps (`pyyaml` / remote GitHub Actions runner execution unverified offline).
   - Live microphone/camera voice & round-video capture remains pending (`RodioSymphoniaAudio` playback/decoding/cover-art/position-memory/`Clear Cache` are implemented).
   - Tier P2 items remaining (`MIGRATION_CHECKLIST.md` `[ ]`): out-of-process JS plugin runtime (`-noplugins` flag gated), RSA-4096 self-updater (`current6` / `UpdatesPublicKey`), 1-to-1/Group Calls, HTML/JSON Chat Export, Business/Stars/Gifts UI, `divan` / H3 5M-row Fjall-vs-Redb benchmarks, and 3-step `llvm-profdata` PGO (`llvm-tools-preview` absent locally). Both `tdata/` AES-256-IGE session/settings decryption & import AND `ayudata.db` `legacy-import` SQLite migration are implemented & verified.
