# LuxuryGram Rust + GPUI Rewrite — Final Engineering Report

## Executive Summary

The Rust + GPUI rewrite of **LuxuryGram Desktop (`v1.0.26`)** inside `d:\Projects\LuxuryGram\rust-app` cleanly passes all source hygiene, formatting, strict lint (`-D warnings`), documentation, asset/token/localization parity, unit/integration, and release `--headless-smoke` verification gates across **11 crates**, **`196` `.rs` files**, and **`67,229` lines of code**. Ten crates strictly enforce `#![forbid(unsafe_code)]`, while `crates/win-capture-guard` provides the sole audited, `// SAFETY:`-documented Win32 `SetWindowDisplayAffinity` boundary for OS-level Streamer Mode capture protection.

- **Clean Workspace Verification (`rustc 1.99.0`, `CARGO_INCREMENTAL=0`, clean `target\debug` before `--release`):**
  - `xtask verify`: **11 crates, 196 files, 0 violations**, `0` clippy/doc warnings, **`157 passed, 0 failed, 0 ignored`** (`--workspace`).
  - `cargo test --workspace --all-features`: **`158 passed, 0 failed, 0 ignored`** (including optional `legacy-import`).
- **Release Binary (`--release`, fat LTO + `codegen-units = 1` + `panic = "abort"`):**
  - Path: `d:\Projects\LuxuryGram\rust-app\target\release\luxurygram.exe`
  - Size: **`37,495,296` bytes** (`35.76 MiB`)
  - SHA-256: `C0AF26C0697CBFA41EA999F4D35A693B65F39D370E37A9714C9B14ADD16D4F00`
  - Verified live & preview `--headless-smoke` runs (`exit 0`, **`6` rich preview dialogs**, `126` embedded app/brand/UI icons via `gpui::AssetRegistry`, `brand_clean: true`).

---

## Workspace Architecture & Crate Inventory

The workspace maintains a strict Clean/Hexagonal boundary: pure models, `SoA` timeline columns, and `dyn`-safe async port traits reside in `crates/domain`; `MTProto`/network and `redb`/`Tantivy` encrypted persistence adapters live in `crates/mtproto` and `crates/storage`; `crates/core` orchestrates executors and snapshots; `crates/ui` renders GPUI views; `crates/win-capture-guard` isolates OS window capture affinity; and `crates/app` composes all adapters, `126` compiled-in assets, CLI switches, and panic sanitization.

| Crate | Package Name | `.rs` Files | Lines | Tests Passed | Responsibility & Key Wave 5–10 Surfaces |
|---|---|---:|---:|---:|---|
| `crates/domain` | `luxurygram-domain` | 10 | 3,837 | 17 | Pure newtypes, `LuxurySettings` (`ClassicDark` default, `avatar_corners = 23`, `ShowPeerIdMode::Hidden`), `DomainError::{Protocol, Transport}`, `GhostConfig`, `SoA` `TimelineColumns`, tracking/URL safety, `features.rs` (`MediaMeta`, `DownloadsSnapshot`, `PlayerSnapshot`, `FunStatSnapshot`, `DialogSortMode`/`FilterBar`, `HiddenEntry`, `HotkeyBinding`), `DialogFilterFlags`, `DialogRowFlags`, `avatar_bytes`/`media_bytes`, `updates.rs` (`TransportUpdate`), `UiSnapshot`, `TransportPort` (23 async methods) |
| `crates/design-tokens` | `luxurygram-design-tokens` | 1 | 1,014 | 3 | 51 scalar UI tokens (`luxury*.style`), 8-color peer palette, 4 curated theme palettes (`Classic Dark`, `Obsidian Gold`, `Tinted Blue`, `Daylight`), WCAG contrast checks |
| `crates/zxcvbn-translit` | `luxurygram-zxcvbn-translit` | 1 | 452 | 13 | Pure-Rust Cyrillic/Latin dictionary transliterator & strict UTF-8 decoder (zero C++ FFI) |
| `crates/l10n` | `luxurygram-l10n` | 11 | 2,894 | 7 | `318` `LangKey` variants (100% EN+RU), East Slavic CLDR pluralizer, parameterized formatters, `sanitize_branding` |
| `crates/mtproto` | `luxurygram-mtproto` | 11 | 9,505 | 30 | Layer 233 `grammers-client`/`grammers-mtsender`/`grammers-mtproto` (`libsql` disabled, `transport::Full::new()`), open credentials fallback (`611_335`), `tdesktop` `initConnection` identity (`7.5.1 x64`, Win11/DMI device model, `locate-locale`), rich RPC/transport errors, phone normalization, live `updates_pump`, full `DialogFilterFlags`/`pinned_peers`/`color_id`, `status_label` & single-line previews, `expand_stripped_jpeg` avatar + inline media thumbs, `12s` QR login timeout, `ReceiveOnlyMode` block, `WsRouteTable`, SOCKS5/HTTP/`dd`/`ee` fake-TLS, `vmess://`/`vless://` loopback bridge |
| `crates/storage` | `luxurygram-storage` | 11 | 4,324 | 8 / 9 (`--all-features`) | `RedbSessionVault` (`Argon2id` + `ChaCha20-Poly1305`), `RedbArchiveRepository` (`rkyv` + `LZ4` incl. `StoredMediaMeta`), `TantivySearchIndex` (`NgramTokenizer(3,3,false)` + 2-char Rayon fallback), `DiskMediaCache` (`blake3`), atomic `JsonSettingsRepository` (`.broken` rescue), `--features legacy-import` (`ayudata.db`) |
| `crates/core` | `luxurygram-core` | 58 | 18,157 | 43 | `ComputeBudget` executors, `CoreEngine`, `--preview` `AuthState::Authorized` boot + initials avatars + dynamic `All Chats`/`Все чаты` folder title + `Legacy Releases Archive` excluded sample, Windows/POSIX Ru locale auto-detect (`locate-locale`), live `TransportUpdate` loop, `matches_folder` + `folder_tags` + unread totals, bounded async avatar (`6`) & inline media (`4`) prefetch, auto-QR + honest `ConnectionPhase`, Ghost + `LuxuryWorker`, Anti-Recall + Watcher + `PresenceTracker`, `FilterEngine` + Zalgo + `ShadowBanSet`, `ForwardPlanner` + Message Shot PNG, `DownloadsManager`, `PlayerController`, `MultiTranslator`, `FunStatClient`, loopback DPI `webapp_proxy`, `RodioSymphoniaAudio`, palette quantizer |
| `crates/ui` | `luxurygram-ui` | 78 | 21,322 | 13 | GPUI-CE `0.3.0` shell (`ClassicDark` default tdesktop Night palette), `icon_tint.rs` `ImageSource::Custom` BGRA PNG tint cache, 1:1 TDesktop `tdesktop.rs` primitives (`checkbox_control` crisp `✓`, `flat_text_btn`, `tdesktop_section_divider`, `modal_close_icon_button` `24px`), `364px` `QuickSettings` (`↑↓` connection row, `100..150%` scale slider, 4 mini theme cards, 9 accent dots + `Default theme accent`, `LuxuryGram Preferences`), `LanguagePicker`/`ProxySettings` (stacked WS strip)/`CountryPicker` w/ `SearchFlat`, `28px` titlebar, borderless `#17212B` `intro.style` onboarding (`SETTINGS`, `+7`/Russian Federation default, 5-box OTP, 2FA Eye, `v1.0.26 x64`), `68px` rail + `main_menu`, zero-overlap `dialogs_row` + `⇅` sort glyph, `72px` Profile tab + code `Copy`, `46px` composer, `icons.rs` (`96` UI + `12` app), `MicaAltBackdrop`, Issue #2/#4/#6, 6 visual modals |
| `crates/win-capture-guard` | `luxurygram-win-capture-guard` | 1 | 230 | 2 | Isolated Win32 `SetWindowDisplayAffinity` (`WDA_EXCLUDEFROMCAPTURE` -> `WDA_MONITOR` fallback on `ERROR_INVALID_PARAMETER`, `WDA_NONE`) crate with 1 audited `unsafe` block + `#[cfg(windows)]` gated error test import & safe non-Windows no-op |
| `crates/app` | `luxurygram` | 7 | 1,921 | 9 | `mimalloc`, `rustls::crypto::ring`, `tracing_subscriber` + redacting panic hook, `clap` CLI, `asset_catalog.rs` embedding all `126` icons/brand assets with `LuxuryAssetSource::list("")` (`"icons/..."` + normalized keys) and transparent luminance-to-alpha mask PNG conversion (`#RRGGBB`/`#RRGGBBAA` cache), `HasWindowHandle` + `window.observe` -> `win-capture-guard` wiring |
| `crates/xtask` | `xtask` | 7 | 3,573 | 12 | Source hygiene scanner (enforcing `#![forbid(unsafe_code)]` on 10 crates + single-block `win-capture-guard` rule), `sync-assets` (`127` manifest-verified files with CRLF/LF text normalization), `check-parity`, `verify`, `pgo-build` |
| **Total** | **11 crates** | **196** | **67,229** | **157 / 158** | **Zero warnings (`-D warnings`), zero scanner violations, zero ignored/failed tests** |

---

## Multithreading & `SoA` Memory Architecture

1. **CPU-Aware `ComputeBudget` (`crates/core/src/runtime.rs`):** Reserves 1 logical CPU for the GPUI UI foreground thread (`workers = max(1, effective - 1)`), sizes Tokio async I/O workers (`clamp((workers + 1) / 2, 2, 8)`), Rayon CPU workers (`workers`), and a coalesced `StorageWriterActor` thread for non-blocking ACID `redb` writes.
2. **Lock-Free Read Path (`ArcSwap<UiSnapshot>`) & Bounded Queues (`flume`):** `LuxuryGramShell::render()` reads immutable snapshots lock-free without awaiting Tokio or blocking on disk/network I/O, while mutations dispatch over bounded `flume` buses (`CoreCommand` -> `CoreEngine` -> `CoreEvent`).
3. **Structure-of-Arrays (`SoA`) Timeline (`crates/domain/src/kernels.rs`):** Splits compact hot scroll/grouping columns (`TimelineColumns`) from `ColdMessagePayloads` (texts, entities, reactions, `MediaMeta`) so 100k-message grouping and `fold_rekey_anchor` remain cache-local.

---

## Observed Wave 10 Verification Results (Clean `target\debug` Before `--release`)

Executed sequentially in `d:\Projects\LuxuryGram\rust-app` (`rustc 1.99.0`, `CARGO_INCREMENTAL=0`) with CI automation configured in `d:\Projects\LuxuryGram\.github\workflows\rust.yml`:

| Check / Artifact | Configuration / Command | Observed Result |
|---|---|---|
| Asset, Token & L10n Parity | `cargo run -p xtask -- check-parity` | **PASS** — `4 theme presets, 8 peer colors, 318 EN+RU l10n keys, 12 app icons, 6 brand assets, 96 UI icons` |
| Workspace Hygiene, Lint, Tests, Docs | `cargo run -p xtask -- verify` | **PASS** — `11 crates, 196 files, 0 violations`, `fmt --check` OK, `clippy --all-targets --all-features -- -D warnings` OK, `cargo test --workspace` **`157 passed, 0 failed, 0 ignored`**, `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` OK |
| Full Feature Test Matrix | `cargo test --workspace --all-features` | **PASS** — **`158 passed, 0 failed, 0 ignored`** |
| Release Fat-LTO Build | `cargo build --release -p luxurygram` | **PASS** (`6m 40s`) — `target\release\luxurygram.exe` (`37,495,296` bytes / `35.76 MiB`), SHA-256 `C0AF26C0697CBFA41EA999F4D35A693B65F39D370E37A9714C9B14ADD16D4F00` |
| Release Version | `.\target\release\luxurygram.exe --version` | **PASS** (`exit 0`) — `luxurygram 1.0.26` |
| Release Headless Smoke (Live) | `.\target\release\luxurygram.exe --headless-smoke` | **PASS** (`exit 0`) — `start_mode: "live"`, `snapshot_generation: 2`, `dialog_count: 0`, `icon_dimensions: [256, 256]`, `icon_bytes: 128880`, `brand_clean: true` |
| Release Headless Smoke (Preview) | `.\target\release\luxurygram.exe --preview -ghost -scale 125 --headless-smoke` | **PASS** (`exit 0`) — `start_mode: "preview"`, `cli_ghost_forced: "Enabled"`, `ui_scale_percent: 125`, `effective_ghost_suppressed: "Enabled"`, `snapshot_generation: 3`, `dialog_count: 6`, `icon_bytes: 128880`, `brand_clean: true` |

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

- **Executable:** `d:\Projects\LuxuryGram\rust-app\target\release\luxurygram.exe` (`37,495,296` bytes, SHA-256 `C0AF26C0697CBFA41EA999F4D35A693B65F39D370E37A9714C9B14ADD16D4F00`).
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

1. **Live Telegram Server & FunStat Network Calls:** All 23 `TransportPort` methods (`export_qr_login`, `poll_qr_login`, `request_login_code`, `verify_auth_code`, `verify_2fa_password`, `import_bot_token`, `subscribe_updates`, `fetch_dialogs`, `fetch_folders`, `fetch_history_page`, `send_text_message`, `send_media_file`, `edit_message`, `delete_messages`, `forward_messages`, `mark_history_read`, `download_media_file`, `fetch_peer_avatar`, `set_offline_status`, `set_receive_only_mode`, `probe_dc_rtt_ms`, etc.) and `FunStatClient` endpoints are implemented in `crates/mtproto` / `crates/core` and tested offline against unit/mock contracts, but **no live Telegram DC session or external FunStat/proxy tunnel executed in this offline environment**.
2. **Interactive Desktop GPU Window Session:** `gpui::TestApp` checks, asset compilation, and `win-capture-guard` wiring passed (`157/157`, `158/158` `--all-features`), and `--headless-smoke` booted cleanly on the release binary, while **interactive desktop window rendering (Mica Alt visual appearance, live mouse/IME input, and live `SetWindowDisplayAffinity` screen-capture test) was not visually inspected interactively** in Wave 10.
3. **Remote GitHub Actions CI & Remaining Deferred Surfaces:**
   - `.github/workflows/rust.yml` was authored & verified locally against equivalent Windows Cargo steps (`pyyaml` / remote GitHub Actions runner execution unverified offline).
   - Live microphone/camera voice & round-video capture remains pending (`RodioSymphoniaAudio` playback/decoding/cover-art/position-memory/`Clear Cache` are implemented).
   - Tier P2 items remaining (`MIGRATION_CHECKLIST.md` `[ ]`): out-of-process JS plugin runtime (`-noplugins` flag gated), RSA-4096 self-updater (`current6` / `UpdatesPublicKey`), legacy `tdata/` AES-IGE decryptor (`ayudata.db` `legacy-import` SQLite reader IS implemented & tested), 1-to-1/Group Calls, HTML/JSON Chat Export, Business/Stars/Gifts UI, `divan` / H3 5M-row Fjall-vs-Redb benchmarks, and 3-step `llvm-profdata` PGO (`llvm-tools-preview` absent locally).
