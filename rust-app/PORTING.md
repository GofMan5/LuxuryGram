# Porting Notes — LuxuryGram C++/Qt to Safe Rust + GPUI

This document records the behavioral mapping, test parity, intentional specification differences, preserved upstream quirks, CI integration, and reproducible verification gates for the Rust + GPUI rewrite of **LuxuryGram** in `rust-app/`.

## Workspace Dependency Topology

The workspace enforces a strict Clean/Hexagonal DAG across **11 crates** (`[workspace.lints]` with `clippy::pedantic`, `max-fn-params-bools = 0`, `#![forbid(unsafe_code)]` on 10 crates, and `crates/win-capture-guard` isolated as the sole audited Win32 `unsafe` FFI boundary):

```text
luxurygram (crates/app) ──► luxurygram-ui (crates/ui) ──────► luxurygram-design-tokens
        │                         │                                    ▲
        ├──► luxurygram-core ─────┴──► luxurygram-l10n                 │
        │        │                                                     │
        ├──► luxurygram-mtproto ──► luxurygram-domain ◄────────────────┘
        │                                 ▲
        ├──► luxurygram-storage ──────────┘
        └──► luxurygram-win-capture-guard (sole audited Win32 SetWindowDisplayAffinity FFI)

luxurygram-zxcvbn-translit (standalone leaf consumed by domain/core)
xtask (verification scanner, asset sync, theme/l10n/UI-icon parity checker, PGO runner)
```

---

## API & Module Mapping

| Original C++ / Qt Symbol or File | Rust Crate & Symbol | Notes |
|---|---|---|
| `Telegram/SourceFiles/config.h` (`AppId`, `AppHash`, `LuxuryVersionStr`, branding constants) | `crates/domain/src/config.rs` (`LUXURY_PRODUCT_NAME`, `LUXURY_PRODUCT_VERSION = "0.0.1"`), `crates/mtproto/src/config.rs` (`ApiCredentials::open_desktop_fallback`, `MtprotoConfig::from_env_optional`, re-exported version constants), `crates/app/src/cli.rs` (`RawAppCli`) | Falls back to open-source desktop credentials (`611_335` / `d524b414d21f4d37f08684c1df41ac9c`) when env vars are unset; preserves upstream `tdesktop`/`tg` protocol IDs while unifying product version to `LuxuryGram Desktop v0.0.1` across all crates (`0` stale `1.0.26` occurrences). |
| `Telegram/SourceFiles/luxury/luxury_settings.*` & `Global` toggles | `crates/domain/src/{settings,features}.rs` (`LuxurySettings`, `GhostConfig`, `SpyToggles`, `GeneralToggles`, `DialogSortMode`, `DialogFilterBar`, `HiddenEntry`, `HotkeyBinding`), `crates/storage/src/settings_store.rs` (`JsonSettingsRepository`) | `SettingsRepository` enforces UTF-8 + `4 MiB` (`MAX_SETTINGS_BYTES`) cap, atomic temp-file write + rename, `.broken` rescue, plus JSON export/import and `AUTO_BACKUP_SETTINGS_TO_SAVED` notice. |
| `Telegram/SourceFiles/luxury/features/ghost_mode/*` & `LuxuryWorker` | `crates/core/src/{ghost,ghost_worker}.rs` (`GhostEngine`, `LuxuryWorker`, `OfflineStatusSender`) | Global + 64 per-account profiles (`MAX_GHOST_ACCOUNT_PROFILES`), 5 Shift-lockable flags, `markReadAfterAction` vs `useScheduledMessages` exclusions, `account.updateStatus(offline: true)` via `TransportPort::set_offline_status`, and `RECEIVE_ONLY_MODE` outgoing RPC guard (`MtprotoError::ReceiveOnlyBlocked`). |
| `Telegram/SourceFiles/luxury/features/streamer_mode/platform/win/streamer_mode_win.cpp` | `crates/win-capture-guard/src/lib.rs` (`set_window_capture_protection`, `CaptureProtectionMode`), `crates/app/src/main.rs` (`sync_window_streamer_guard`), `crates/ui/src/**` | Calls `SetWindowDisplayAffinity` (`WDA_EXCLUDEFROMCAPTURE` `0x0000_0011` with automatic `ERROR_INVALID_PARAMETER` fallback to `WDA_MONITOR` `0x0000_0001` on pre-2004 Windows 10) alongside UI preview/header redaction; safe no-op on non-Windows. |
| `Telegram/SourceFiles/luxury/features/anti_recall/*` & `ayudata.db` | `crates/storage/src/archive.rs` (`RedbArchiveRepository`), `crates/storage/src/codec.rs` (`StoredMessageRecord`, `StoredMediaMeta`), `crates/storage/src/legacy_import.rs` (`import_ayudata_readonly`) | Deleted/edited history + full `MediaMeta` persisted in `redb` (`rkyv` + optional `LZ4` packing); optional `--features legacy-import` reads C++ `ayudata.db` read-only. |
| `Telegram/SourceFiles/luxury/features/watcher/*` & Watch Media | `crates/core/src/{watcher,watcher_presence}.rs` (`AntiRecallAndWatcher`, `PresenceTracker`), `crates/storage/src/media_cache.rs` (`DiskMediaCache`), `crates/ui/src/modals/watcher_modal.rs` | Disconnect closes open online sessions, prunes beyond 200 rows per `(account, peer)`, indexes `blake3` media cache, and renders `520x480` `WatcherModal` (`All`/`Sessions`/`Events`, sort, 1s ticker). |
| `Telegram/SourceFiles/luxury/features/filters/*` & `shadow_ban` & Zalgo | `crates/core/src/{filters,filters_backup,filters_zalgo}.rs` (`FilterEngine`, `ShadowBanSet`, `filter_zalgo`, `publish_to_dpaste`) | Dual `regex` + `fancy-regex` (`25 ms` budget), `reversed`, exclusions, JSON v2 import/export, 65,536-ID `ShadowBanSet`, and script-safe `filter_zalgo` preserving Burmese/Tibetan/Hebrew/Indic marks. |
| `Telegram/SourceFiles/luxury/features/forward/*` & `message_shot/*` | `crates/core/src/{forwarding,message_shot,message_shot_raster}.rs`, `crates/ui/src/modals/message_shot.rs` | Routes `NativeBatch` chunks through `TransportPort::forward_messages` (with `ForwardAttribution` & `To Saved Messages` submenus) and `LuxuryReupload` via `send_text_message`; interactive Message Shot modal & PNG renderer. |
| `Telegram/SourceFiles/luxury/features/funstat/*` & `translator/*` & `webapp_proxy/*` | `crates/core/src/{funstat,translator,webapp_proxy*}.rs`, `crates/ui/src/modals/funstat_modal.rs` | FunStat profile card + modal (`329f27d12a` layout, 8 user tabs / 2 group tabs + filters), 500-LRU Google/Yandex/Telegram/Native translator, and loopback DPI proxy (DoH + `ClientHello` split). |
| `Telegram/SourceFiles/luxury/ui/boxes/expanded_player_box.*` & `audio*` | `crates/core/src/{audio,audio_decode,palette,palette_quant}.rs`, `crates/ui/src/modals/expanded_player.rs` | `symphonia` + `rodio` actor thread (headless fallback when no audio device exists), `remember_all_playback_positions`, cover-art palette quantization, clickable cover (`open::that`), `Save Cover`, and global `Space` shortcut. |
| `Telegram/SourceFiles/history/*` & `dialogs/*` & `style_core_font.cpp` | `crates/domain/src/{kernels,updates}.rs` (`TimelineColumns`, `SoA`), `crates/core/src/{timeline,engine_downloads,engine_features}.rs`, `crates/ui/src/{dialogs,rail,timeline,modals/downloads_modal}.rs` | `SoA` timeline + anchor stability (`fold_rekey_anchor`), persistent Issue #6 `Select Between` + 9-item compact icon selection bar, Issue #2 dialog sort/filter/Admins/Downloads/Hide/Fit-tabs, and Issue #4 Windows Unicode font fallback (`𖠋`, `𐙚`, `ᨠᩧ`). |
| `Telegram/SourceFiles/storage/*` (`localstorage.cpp`, `storage_account.cpp`, `storage_domain.cpp`, `logs.cpp` `cWorkingDir()`) | `crates/storage/src/{tdata_crypto,tdata_format,tdata_keydata,tdata_settings,tdata_vault,settings_store}.rs`, `crates/app/src/{paths,bootstrap}.rs` | Pure-Rust 1:1 `tdesktop` `tdata/` encrypted vault (`key_datas`, `D877F783D5D3EF8Cs` `dbiMtpAuthorization`, encrypted `session_state.dat`, passcode unlock, multi-account `data`/`data#2`, bare C++ `tdata/` import synthesis, dual-synced `settingss` alongside `tdata/luxury_settings.json`, zero `vault.key`/`vault.redb`) plus Windows portable `<exe_dir>\tdata\` probe with `%APPDATA%\LuxuryGram Desktop\tdata` fallback. |
| `Telegram/SourceFiles/mtproto/*` | `crates/mtproto/src/{config,client,client_ops,session_vault_codec,device_identity,media_ops,updates_pump,proxy,vmess_vless,ws_transport}.rs` (`LuxuryMtprotoAdapter`) | Layer 233 `grammers-client` / `grammers-mtsender` / `grammers-mtproto` (`libsql` disabled, `transport::Full::new()`), `tdesktop` `initConnection` (`7.5.1 x64`, DMI/Registry device model, `os_info`, `locate-locale`), QR/Phone/2FA/BotToken auth (`finalize_login` flush + `restore_sessions` + built-in DC IP preservation), live `updates_pump`, `iter_dialogs`, `getDialogFilters`, `upload_and_send_media`, `download_media_file`, `WsRouteTable`, SOCKS5, HTTP CONNECT, `dd`/`ee` fake-TLS, and `vmess://` / `vless://` loopback bridge. |
| `Telegram/SourceFiles/_other/zxcvbn_translit.cpp` & `lang/*` & `Telegram/Resources/**` & `style_core_font.cpp` | `crates/zxcvbn-translit`, `crates/l10n` (`318` EN+RU keys), `crates/design-tokens` (`51` tokens, `4` themes), `crates/ui/src/fonts.rs` (`assets/fonts/*.ttf`), `crates/app/src/{assets,asset_catalog}.rs`, `crates/ui/src/icon_tint.rs` | Pure-Rust Cyrillic/Latin transliterator, EN+RU localization + CLDR plurals + brand sanitizer, bundled `Open Sans` + `Vazirmatn UI NL` TTF fonts registered via `cx.text_system().add_fonts(...)` (fallback `Segoe UI`, `Segoe UI Emoji` before `Segoe UI Symbol`, 8 Rare Unicode fallbacks, `luxury_mono_font` in code blocks), and `127` cataloged app/brand/UI icons (`97` UI icons incl. `intro_qr_plane`) served via `LuxuryAssetSource` + `icon_tint.rs`. |

---

## Test Mapping

| Original C++ / Issue Target | Rust Test (`crate::...`) | Status |
|---|---|---|
| `zxcvbn_translit` UTF-8 & Cyrillic parity (`7` cases + fuzz) | `crates/zxcvbn-translit`: 13 unit/proptest tests | PASS (`13/13`) |
| Domain IDs, `config.rs` (`LUXURY_PRODUCT_VERSION = "0.0.1"`), `GhostConfig`, tracking stripper, `SoA` grouping/rekey, Wave 5–13 models (`DialogFilterFlags`, `DialogRowFlags`, `ClassicDark` defaults, `accent_override_rgb`, `RestoredSessionInfo`) | `crates/domain`: 19 unit/proptest/rstest tests | PASS (`19/19`) |
| `luxury*.style` tokens, contrast ratios, 8 peer colors, 4 theme presets | `crates/design-tokens`: 3 unit tests + `xtask check-parity` | PASS (`3/3`) |
| EN+RU `l10n` key coverage, East Slavic plural rules, placeholders, branding | `crates/l10n/tests/l10n_coverage.rs`: 7 integration tests + `xtask check-parity` | PASS (`7/7`) |
| Layer 233 TL builders, `transport::Full::new()`, `611_335` open fallback, `tdesktop` `initConnection` (`7.5.1 x64`, Windows/DMI model, `os_info`, `locate-locale`), `session_vault_codec` (`import_blob` + `finalize_login` + `restore_sessions`), rich `DomainError::{Protocol, Transport}` mapping, QR/OTP/2FA/BotToken/Media/Updates/`DialogFilterFlags`/ReceiveOnly/`WsRouteTable`/`vmess`/`vless` | `crates/mtproto`: 31 unit + 1 integration (`session_restore`) tests | PASS (`32/32`) |
| Pure-Rust `tdata/` (`key_datas`, `D877F783D5D3EF8Cs`, `session_state.dat`, `settingss`, bare C++ `tdata` import, passcode & multi-account), `RedbSessionVault`, `redb` archive + `MediaMeta` `rkyv`, Tantivy trigram/2-char, media cache, atomic `.broken` settings, `ayudata.db` | `crates/storage`: 11 unit + 7 `storage_integration` + 4 `tdata_integration` (`21` default / `22` with `--all-features` `legacy-import`) | PASS (`22/22` `--all-features`) |
| Seeded A/B differential parity (`zxcvbn-translit`, `SoA` grouping/rekey, tracking stripper, URL safety, Ghost scheduling/exclusions) | `crates/core/tests/parity_ab.rs`: 4 tests over 6 `SplitMix64` seeds | PASS (`4/4`) |
| Core engine (`Live` `restore_live_sessions`, zero-QR authorized boot, async workspace sync + settings/proxy persistence), Ghost, Anti-Recall, Watcher, Filters, Forwarding, Audio/Translator, WebApp DPI proxy, `TransportPort` wiring, `--preview`, `locate-locale` | `crates/core`: 4 unit (`engine_folders`, `engine_seed`) + 40 integration tests across 12 suites (`44` total in `core`) | PASS (`44/44`) |
| GPUI shell, `ClassicDark` tdesktop theme, `0.0.1` version strings, bundled `Open Sans` + `Vazirmatn UI NL` fonts (`Segoe UI Emoji` before `Segoe UI Symbol`, 8 Rare Unicode fallbacks, `luxury_mono_font`), persistent `accent_override_rgb` (`MICA_BACKDROP` preserved), `icon_tint.rs`, Modern Two-Pane `820x600` Settings Hub (`QuickSettingsSection`, `sleek_sidebar_nav_row`, `[Русский]/[English]` & `[100%|110%|125%|150%]` pills, `compact_toggle_knob`, theme cards, 3 transport cards, Ghost/Anti-Recall/Streamer, `About v0.0.1`) + upgraded `ControlCenter`, `180x180` `gpui::canvas` QR inside `204x204` white frame w/ rounded eyes + `44x44` `#40A7E3` `intro_qr_plane` badge + `440px` single-line `1.`/`2.`/`3.` steps + Phone/`DOWN_ARROW`/BotToken, `68px` rail + `main_menu`, `dialogs_row`, Profile tab, `46px` composer, Issue #2/#4/#6 | `crates/ui`: 15 unit/GPUI `TestApp` tests (`fonts::tests` + `tests::*` + `tests_wave5::*` + `tests_wave7::*` + `tests_wave8::*` + `tests_wave9::*`) | PASS (`15/15`) |
| Win32 `SetWindowDisplayAffinity` `WDA_EXCLUDEFROMCAPTURE` / `WDA_MONITOR` fallback & non-Win32 rejection | `crates/win-capture-guard`: 2 unit tests | PASS (`2/2`) |
| CLI switches (`0.0.1`), Windows portable `cWorkingDir()` (`<exe_dir>\tdata\` / `%APPDATA%`), `TdesktopSessionVault` wiring (zero `vault.key`/`vault.redb`), `register_bundled_fonts`, panic redaction, `127`-entry `LuxuryAssetSource`, Streamer guard, end-to-end `CoreEngine`+`UiBridge` headless smoke | `crates/app`: 11 unit tests + release `--version` & `--headless-smoke` | PASS (`11/11`) |
| Source hygiene scanner (`forbid(unsafe_code)`, `win-capture-guard` exemption, zero stubs), asset sync (CRLF/LF text normalization), token/l10n parity, PGO dry-run | `crates/xtask`: 12 unit tests + `xtask verify` + `xtask check-parity` | PASS (`12/12`) |

---

## Deliberate Differences

1. **Zero `unsafe` Except One Audited Win32 Capture-Guard Boundary:** Ten of the eleven workspace crates enforce `#![forbid(unsafe_code)]`. `crates/win-capture-guard` is explicitly isolated in `rust-app/Cargo.toml` and `crates/xtask/src/scanner.rs` to hold a single `#[expect(unsafe_code)]` / `// SAFETY:` block calling `SetWindowDisplayAffinity` on Windows (`#cfg(not(windows))` compiles to `Ok(())`).
2. **Pure-Rust Infrastructure Stack:** Qt/SQLite/OpenSSL/FFmpeg hot paths are replaced with `gpui-ce`, `redb`, `tantivy`, pure-Rust `AES-256-IGE`/`PBKDF2`/`SHA-1`/`SHA-2`/`MD5` `tdata` codecs, `chacha20poly1305`, `argon2`, `blake3`, `rustls` (`ring`), and `symphonia` + `rodio`. Only optional `ayudata.db` migration (`--features legacy-import`) links bundled `rusqlite` read-only.
3. **Zero-Multi-Bool & Checked Newtype Contracts:** `clippy.toml` (`max-fn-params-bools = 0`) eliminates boolean flag ambiguity using typed enums (`ToggleState`, `ForwardAttribution`, `CaptureProtectionMode`, `DialogSortMode`, `DialogFilterBar`, `DownloadCategory`, `DownloadScope`, `MarkReadMode`) and `bitflags`.
4. **Offline Delivery Boundaries:** Live Telegram DC network calls, interactive desktop GPU rendering (`launch_gui`), live microphone/camera recording, out-of-process JS plugin execution, RSA-4096 self-updater, Calls, HTML/JSON Chat Export, and Business/Stars/Gifts remain outside verified runtime scope.

---

## Preserved Quirks

- **Legacy Single-Dash CLI Switches:** `crates/app/src/cli.rs` normalizes `-workdir`, `-key`, `-ghost`, `-noplugins`, `-scale`, `-preview`, and `-headless-smoke` alongside `--flag` equivalents.
- **Ghost Mutual Exclusions & Receive-Only Semantics:** `useScheduledMessages` suppresses `markReadAfterAction`, per-chat `GhostSendWithoutSound` mandates compose with `-ghost`, and `RECEIVE_ONLY_MODE` blocks all 7 outgoing RPC mutations cleanly.
- **Topic Fallback, Zalgo Exemptions & Issue #6 Range Selection:** Preserves `(topic_id == requested || topic_id == TopicId::NONE)` archive queries, Burmese/Tibetan/Hebrew/Indic exemption parity in `filter_zalgo`, byte-for-byte UTF-8 rejection in `zxcvbn-translit`, and extending `SelectBetweenMessages` ranges monotonically up to the selection limit.

---

## Verification, CI & Parity Commands

All commands executed cleanly (`target\debug` cleaned prior to verification & release) with `rustc 1.99.0` (`x86_64-pc-windows-msvc`) and `CARGO_INCREMENTAL=0` in `d:\Projects\LuxuryGram\rust-app` (automated in CI via `.github/workflows/rust.yml` for `rust` branch pushes/PRs, with `branches-ignore: [rust]` / `'!rust'` isolating C++/Qt workflows):

- `cargo run -p xtask -- check-parity` -> **PASS** (`4 theme presets, 8 peer colors, 318 EN+RU l10n keys, 12 app icons, 6 brand assets, 97 UI icons`)
- `cargo run -p xtask -- verify` -> **PASS** (`11 crates, 207 files, 0 violations`, `cargo fmt --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace` `179 passed, 0 failed`, `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`)
- `cargo test --workspace --all-features` -> **PASS** (**`180 passed, 0 failed, 0 ignored`**)
- `cargo build --release -p luxurygram` -> **PASS** (`target\release\luxurygram.exe`, `38,615,552` bytes, SHA-256 `88EFDB704AEFC0B5C1BAEF105A20CA56BD1E724208C1F23A9C9BFCAAF9D1DEE0`, fat LTO + `codegen-units = 1` + `panic = "abort"`)
- `.\target\release\luxurygram.exe --version` -> **PASS** (`luxurygram 0.0.1`)
- `.\target\release\luxurygram.exe --headless-smoke` -> **PASS** (exit `0`, `version: "0.0.1"`, `start_mode: "live"`, `snapshot_generation: 2`, `dialog_count: 0`, `icon_dimensions: [256, 256]`, `icon_bytes: 128880`, `brand_clean: true`)
- `crates/core/tests/parity_ab.rs` -> **PASS** (`4/4` tests across 6 deterministic `SplitMix64` seeds)
- **GPUI Knowledge Capture (`AGENTS.md` + `rust-app/GPUI_FIELD_HISTORY.md`):** Proven GPUI rendering, font-loading, `canvas`, and Win32 verification patterns are recorded in `GPUI_FIELD_HISTORY.md` for distilling into the `luxury-rust` skill.
