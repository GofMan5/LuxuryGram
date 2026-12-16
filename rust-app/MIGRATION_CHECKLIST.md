# LuxuryGram Pure-Rust + GPUI Migration Checklist

> **Tracking Rule:** Work through each subsystem item by item, verify with `cargo fmt --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, and `cargo test --workspace --all-features`, and mark `[x]` only after tests pass.
> **References:** [AUDIT_AND_STACK.md](AUDIT_AND_STACK.md), [docs/AUDIT_FEATURES.md](docs/AUDIT_FEATURES.md), [docs/GPUI_AND_THEME_SPEC.md](docs/GPUI_AND_THEME_SPEC.md), [docs/VISUAL_PARITY_CHECKLIST.md](docs/VISUAL_PARITY_CHECKLIST.md), [PORTING.md](PORTING.md), [FINAL_REPORT.md](FINAL_REPORT.md).

---

## Stage 2 — Workspace Foundation & Frozen Contracts

- [x] `Cargo.toml`, `clippy.toml`, `.gitignore`, and workspace skeleton crates (`domain`, `design-tokens`, `zxcvbn-translit`, `l10n`, `mtproto`, `storage`, `core`, `ui`, `win-capture-guard`, `app`, `xtask`, version `0.0.1`)
- [x] `crates/domain` (`luxurygram-domain`): zero-I/O, zero-UI, `#![forbid(unsafe_code)]`, `config.rs` (`LUXURY_PRODUCT_NAME`, `LUXURY_PRODUCT_VERSION = "0.0.1"`), newtypes, `LuxurySettings` (`ClassicDark` default, `accent_override_rgb`, `avatar_corners = 23`, `ShowPeerIdMode::Hidden`), `DomainError::{Protocol, Transport}`, `GhostConfig`, `SoA` timeline & grouping, Wave 5–13 models/snapshots/updates (`features.rs`, `updates.rs`, `DialogFilterFlags`, `DialogRowFlags`, `RestoredSessionInfo`), link tracking stripper, URL safety, `CoreCommand`/`CoreEvent`/`UiSnapshot`, and `dyn`-safe port traits (`19/19` tests)
- [x] `crates/design-tokens` (`luxurygram-design-tokens`): 51 fork scalar tokens, core layout composites, `argb_to_rgba`, 8-color peer palette, 4 curated themes (`3/3` tests)
- [x] `crates/zxcvbn-translit` (`luxurygram-zxcvbn-translit`): pure-Rust Cyrillic/Latin passcode strength transliterator (zero `unsafe` FFI, 7/7 parity + `proptest`, `13/13` tests)
- [x] `crates/l10n` (`luxurygram-l10n`): 318 EN+RU translations, CLDR plural classifier, LuxuryGram branding sanitizer (`7/7` tests)

---

## Tier P0 — Shippable E2E Core Client (MTProto, Encrypted Storage, GPUI Shell)

### `crates/mtproto`
- [x] `grammers-client` / `grammers-mtsender` / `grammers-mtproto` adapter implementing `TransportPort` (Layer 233, `transport::Full::new()`; incl. `tdesktop` `initConnection` identity `7.5.1 x64`, `session_vault_codec.rs` built-in DC IP restoration + `finalize_login` vault flush across QR/OTP/2FA/BotToken, `restore_sessions`, live `updates_pump`, `iter_dialogs`, `getDialogFilters` w/ full `DialogFilterFlags`, `fetch_peer_avatar_bytes`, `download_media_file`, `send_media_file`, `mark_history_read`, `ReceiveOnlyMode` guard, rich `DomainError::{Protocol, Transport}` mapping, phone normalization, and open `611_335` credentials fallback; unit/contract-tested offline, live Telegram DC server unverified offline)
- [x] Built-in DC topology (Prod 1–5, 203; Test 1–3) + concurrent DC racing & failover
- [x] Built-in WebSocket MTProto transport (`wss://kws{1..5|203}[-1].web.telegram.org/apiws`, pinned front `149.154.167.220:443`, `WsRouteTable` cooldown/fallback ladder)
- [x] Proxy transports: SOCKS5 (`grammers-mtsender`), HTTP CONNECT, MTProto `dd`/`ee` obfuscated2 fake-TLS, plus `vmess://` / `vless://` parser & local loopback SOCKS5/HTTP bridge (`32/32` tests)
- [x] FloodWait handling + `networkSpeedBoost` multi-session scaling (8 -> 16 DC sessions)

### `crates/storage`
- [x] `SessionVaultPort`: pure-Rust 1:1 `tdesktop` `TdesktopSessionVault` (`tdata/key_datas`, `D877F783D5D3EF8Cs` `dbiMtpAuthorization`, encrypted `session_state.dat`, passcode unlock, multi-account `data`/`data#2`, bare C++ `tdata/` import synthesis, zero `vault.key`/`vault.redb`) plus `RedbSessionVault` (`Argon2id` + `ChaCha20-Poly1305`)
- [x] `SettingsRepository`: atomic `luxury_settings.json` (`4 MiB` cap, `500 ms` write coalesce, `.broken` rescue) dual-synced with `tdata/settingss` (auto-importing `ui_scale_percent` & `theme_preset` when JSON is absent)
- [x] `MediaCachePort`: content-addressed `blake3` disk cache + partial cleanup
- [x] `ArchiveRepository`: `redb` ACID tables for deleted/edited messages (incl. `StoredMediaMeta`), Watcher logs, and filters
- [x] `SearchIndexPort`: `tantivy` `NgramTokenizer(3, 3, false)` + `LowerCaser` index + exact verification (`21/21` default, `22/22` `--all-features`)

### `crates/core`
- [x] CPU-aware `ComputeBudget` executor setup (Tokio I/O + Rayon CPU pool reserving 1 UI core + dedicated storage writer thread)
- [x] Bounded `flume` command/event bus + lock-free `ArcSwap<UiSnapshot>` publisher
- [x] Auth onboarding engine (`Live` boot `restore_live_sessions` -> immediate `AuthState::Authorized` skipping QR poll + non-blocking workspace sync w/ 8s timeout, `auth.exportLoginToken` auto-QR + `poll_qr_login`, `--preview` boot, honest `ConnectionPhase`, phone/code, 2FA SRP, `@BotFather` `import_bot_token` wired via `TransportPort`; live DC login unverified offline)
- [x] Dialogs, folders (`matches_folder`, `folder_tags`, dynamic `All Chats`/`Все чаты`, unread totals, `FIT_ALL_FOLDER_TABS`, `DialogFilterBar`, `DialogSortMode`, `AdminsOnly`), bounded async avatar & media prefetch, bidirectional timeline pagination, drafts, `accent_override_rgb`/QuickSettings/Proxy persistence, sending text & media (`send_text_message` / `send_media_file`), basic search, `SelectBetweenMessages`, `DownloadsManager`, live `TransportUpdate` loop, Windows/POSIX `locate-locale` Ru system locale auto-detection (`44/44` tests; live DC roundtrip unverified offline)

### `crates/ui`, `crates/win-capture-guard` & `crates/app`
- [x] `crates/app`: `mimalloc` allocator, `rustls::crypto::ring` init, `tracing-subscriber`, `clap` CLI flags (`-workdir`, `-key`, `-ghost`, `-noplugins`, `-scale`, `--preview`, `--headless-smoke`), secret-redacting panic hook, Windows portable `cWorkingDir()` parity (`<exe_dir>\tdata\` when writable, fallback `%APPDATA%\LuxuryGram Desktop\tdata`), `TdesktopSessionVault` wiring (`tdata/D877F783D5D3EF8C/{archive.redb,search_index}`, `tdata/luxury_settings.json` + `tdata/settingss`, zero `vault.key`/`vault.redb`), `register_bundled_fonts(cx)` + `127` cataloged app/brand/UI icons (`asset_catalog.rs`, incl. `intro_qr_plane`), Win32 Streamer guard observer (`11/11` tests + release `--headless-smoke`)
- [x] `crates/ui`: `ThemeState` (`ClassicDark` default tdesktop Night palette, Obsidian Gold, Tinted Blue, Daylight) + bundled `tdesktop` TTF fonts (`Open Sans` primary + `Vazirmatn UI NL` + `Segoe UI` + `Segoe UI Emoji` before `Segoe UI Symbol` + 8 Rare Unicode fallbacks + `luxury_mono_font` wired to `render_pre_code_card`) + persistent `accent_override_rgb` startup/runtime tinting (`LuxuryTheme::apply_accent_override` preserving `MICA_BACKDROP` alpha) + `icon_tint.rs` (`ImageSource::Custom` BGRA PNG tint cache) + 1:1 TDesktop primitives (`checkbox_control` crisp `✓`, `flat_text_btn`, `tdesktop_section_divider`, `modal_close_icon_button` `24px`, `sleek_sidebar_nav_row`) + Modern Two-Pane `820x600` Settings Hub (`QuickSettingsSection` w/ `220px` soft-accent sidebar, `[Русский]`/`[English]` & `[100%|110%|125%|150%]` segmented pills, `compact_toggle_knob` pill switches, 4 theme preview cards + inline accent swatches, 3 MTProto transport cards, Ghost/Anti-Recall/Streamer toggles, `tdata/` + `About v0.0.1`) + upgraded `ControlCenter` sidebar + `LanguagePicker`, `ProxySettings` (stacked WS strip), searchable `CountryPicker` w/ `InputChromeMode::SearchFlat`, borderless `#17212B` `intro.style` onboarding (single `180x180` `gpui::canvas` QR inside `204x204` `rounded-8px` frame w/ `12px` quiet border, rounded 3-layer finder eyes & `44x44` `#40A7E3` `intro_qr_plane` badge, `440px` single-line EN/RU `1.`/`2.`/`3.` steps, Phone/`DOWN_ARROW`/`+7`/BotToken flow, 5-box OTP, 2FA Eye, `v0.0.1 x64`) + `97` synced UI icons (`icons.rs`)
- [x] Clean `28 px` titlebar (`WindowControlArea` Snap Layouts), `Ctrl+K` command palette, `68 px` folder rail (`FIT_ALL_FOLDER_TABS`, Hamburger `≡` -> animated `276 px` `main_menu` drawer w/ `My Profile` & `LuxuryGram Preferences`)
- [x] Virtualized zero-overlap `68 px` `uniform_list` dialogs (`overflow_hidden()`, single-line previews, `SearchPill` lens/clear, `⇅` sort glyph, real `avatar_bytes` + initials fallback, `folder_tags`, filter/sort/Admins/context menu) & `list()` (`ListAlignment::Bottom`, `FollowMode::Tail`) chat feed with anchor `rekeys`, clean bubbles (`33 px` sender avatar, inline `media_bytes` photo/video rendering, code-block `Copy`, floating Ghost/scroll controls), `72 px` Profile inspector + 3 tiles, Issue #6 9-item compact selection toolbar & persistent `Select Between`, Issue #4 rare Unicode fallbacks (`𖠋`, `𐙚`, `ᨠᩧ`)
- [x] Clean `46 px` `EditableTextState` multi-line IME composer, formatting shortcuts, attachments (`cx.prompt_for_paths`), Bot Token onboarding, 9-tab Control Center, 6 visual modals (`media_viewer`, `message_shot`, `expanded_player`, `watcher_modal`, `funstat_modal`, `downloads_modal`) & About (`LuxuryGram Desktop v0.0.1`) (`15/15` GPUI/unit tests; interactive desktop GPU window visually unverified)
- [x] `crates/win-capture-guard`: isolated single-`unsafe` Win32 `SetWindowDisplayAffinity` (`WDA_EXCLUDEFROMCAPTURE` -> `WDA_MONITOR` fallback on `ERROR_INVALID_PARAMETER`, `WDA_NONE`; `#[cfg(windows)]` gated error test import; `2/2` tests)

---

## Tier P1 — Full LuxuryGram Signature Parity, Media, Search & Multi-Account

- [x] **Ghost Mode & `LuxuryWorker`**: global + 64 per-account profiles, 5 Shift-lockable flags, `markReadAfterAction` vs `useScheduledMessages` exclusions, story Ghost restoration, `SendWithoutSound` / `SendWithSound`, `-ghost` CLI override, `RECEIVE_ONLY_MODE` & `DISABLE_SECRET_CHATS`
- [x] **Anti-Recall & Edit History**: deleted retention (`saveDeletedMessagesEvenWhenLocked`, `saveForBots`, TTL view-once retention), `PendingRevisions` sync probe, forum `(topicId = ? OR topicId = 0)` reads, pseudo-reply conversion, Shared Media exclusion
- [x] **Watcher & Watch Media**: server-only `PresenceTracker` (disconnect continuity breaks, 200/peer cap), `WatchEvent` 1–7, `Watch Media` (`64 MiB`/`2 GiB`, `v2_` naming, `pending/` -> `kept/`), `520x480` `WatcherModal`
- [x] **Filters & Moderation**: `regex` + `fancy-regex` (`25 ms` budget, `reversed`, exclusions, JSON v2 import/export + `dpaste.com`), Shadow Ban (`65536` cap) + `hideFromBlocked`, `filterZalgo` (Burmese/Tibetan/Hebrew/Indic safe), screen-reader parity
- [x] **Forwarding & Message Shot**: `intelligentForward` & chunked re-upload for `noForwards`/deleted/TTL chats, `To Saved Messages` & attribution submenus, `Select messages between` range extension, `Delete my messages`, interactive `MessageShot` modal & PNG renderer (`image`)
- [ ] **Media, Audio & Voice**: `symphonia` + `rodio` expanded audio player + embedded/iTunes cover art + clickable cover + global Spacebar, remember all playback positions, per-file `Clear Cache`, voice/round recording *(playback, decoding, cover art, Expanded Player modal, Spacebar/position memory, and `Clear Cache` are complete & tested; live microphone/camera voice & round-video capture remain pending)*
- [x] **Network, Proxy, OSINT & QoL**: WebApp local loopback DPI proxy (DoH + ClientHello split), FunStat OSINT client + profile card & modal redesign (`329f27d12a`), Google/Yandex/Telegram/Native translator (500-LRU), tracking-param stripper, `@<user_id>` mentions, proxy sponsor ad hide, per-account network power-off, Streamer Mode (`crates/win-capture-guard` `WDA_EXCLUDEFROMCAPTURE` + UI redaction), Hide Chats/Accounts, Hotkeys editor, Settings JSON Backup/Restore, Multi-Account (100/200 cap), `12` App Icons (`126` embedded assets), full EN+RU L10n, `.github/workflows/rust.yml`, & `Ctrl+Shift+P` Telemetry HUD *(live external FunStat/DC calls and interactive GPU `SetWindowDisplayAffinity` screen capture unverified offline)*

---

## Tier P2 — Plugins Sandbox, Secondary Surfaces, Updater, Benchmarks & PGO

- [ ] Out-of-process JS plugin host sandbox (isolated from `gpui-ce`'s ICU4X 2.4 graph, 64 MiB / 250 ms CPU / 10 permissions / consent byte-pinning / SSRF blocker / TL-JSON bridge) *(CLI `-noplugins` gate + Control Center summary tab wired; runtime plugin host pending)*
- [ ] Auto-updater (`current6` RSA-4096 PKCS#1 v1.5 verification against `UpdatesPublicKey`, `LuxuryUpdateVersion` gating)
- [x] Legacy `tdata/` AES-IGE & `./tdata/ayudata.db` (`rusqlite` `legacy-import`) migrator *(both `TdesktopSessionVault` 1:1 `tdata/` `AES-256-IGE` + `TDF$` + `PBKDF2` session/settings decryptor/importer AND `./tdata/ayudata.db` `legacy-import` read-only SQLite importer are implemented & verified)*
- [ ] Secondary upstream surfaces (1-to-1/Group Calls, Chat Export HTML/JSON, Business/Stars/Gifts)
- [ ] `crates/xtask` token/L10n codegen, `criterion` & `divan` benchmarks (100k-msg scroll/read/search, H3 5M-row Fjall vs Redb check), A/B differential parity tests, and 3-step LLVM PGO (`llvm-tools-preview`) *(`xtask check-parity`/`verify`/`sync-assets`/`pgo-build`, `criterion` benches `storage_100k` & `core_hotpaths`, and 6-seed `parity_ab` differential tests are implemented & passed; `divan`, H3 5M-row Fjall vs Redb benchmark, and `llvm-profdata` 3-step PGO remain pending)*
