# LuxuryGram GPUI Visual & Functional Parity Checklist (Wave 5B)

> **Audience:** `@gpui-inspector` (Wave 5B UI implementation) and `@core-engine` (snapshot/command parity).
> **Authoritative Sources:** `Telegram/SourceFiles/luxury/ui/**`, `Telegram/SourceFiles/history/view/history_view_top_bar_widget.cpp`, `Telegram/lib_ui/ui/style/style_core_font.cpp`, commit `329f27d12a` (FunStat redesign), branch `luxurygram-rust` (`rust/apps/luxurygram-shell/src/{theme,dialogs,feed}.rs`), and GitHub Issues `#2`, `#4`, `#6`.

---

## 1. Window Chrome, Win32 Streamer Guard & Theme Palette Parity

- [ ] **Win32 Capture Exclusion (`crates/win-capture-guard`):** When `SpyToggles::STREAMER_MODE` changes (or on window mount when already active), invoke `luxurygram_win_capture_guard::set_window_capture_protection(raw_handle, mode)` using `CaptureProtectionMode::ExcludeFromCapture` (`WDA_EXCLUDEFROMCAPTURE` with automatic `WDA_MONITOR` fallback on pre-2004 Windows 10) vs `CaptureProtectionMode::None` (`WDA_NONE`) via GPUI's `raw_window_handle()`. Keep UI text/preview redaction active simultaneously.
- [ ] **Titlebar & Framing (`crates/ui/src/titlebar.rs`):** Keep `38 px` frameless custom titlebar, Windows 11 `MicaAltBackdrop`, Snap Layout `WindowControlArea` buttons, Streamer Mode status badge, account power/receive-only pill, and `Ctrl+K` command-palette trigger.
- [ ] **Theme Palette Contract (`luxurygram-rust/theme.rs` & `luxurygram-design-tokens`):**
  - Preserve ARGB (`0xAARRGGBB`) -> GPUI RGBA (`0xRRGGBBAA`) conversion (`argb_to_rgba`), reactive re-paint across all 4 curated presets (`Obsidian Gold`, `Classic Dark`, `Tinted Blue`, `Daylight`) and live `.tdesktop-theme` overrides.
  - Ensure all cards (`luxuryWatcherCardRadius = 12 px`, `luxuryFunStatCardRadius = 12 px`, `1 px` hairline borders, translucent pill fills at `14%`/`38%` border alpha) derive from active theme colors with zero hardcoded light-only/dark-only colors.

---

## 2. Embedded Real PNG/SVG Iconography (`rust-app/assets/icons/ui/`)

Replace placeholder glyphs/emojis across toolbars, context menus, badges, and buttons with embedded real icons synced by `@xtask-builder`:

- [ ] **Luxury Branded Icons (`assets/icons/ui/luxury/`):** `burnt`, `channel`, `contacts_mutual`, `edited`, `edits_history`, `ghost`, `ghost_mode_global`, `ghost_tray`, `history_file_plugin`, `lread`, `nocover.svg`, `repeat`, `sread`, `streamer`, `top_bar_admins`, `top_bar_recent_actions`, `to_beginning`, `trash_bin`, plus `message_field/{attach,commands,emoji,ttl,voice}`.
- [ ] **Common & Folder Icons (`assets/icons/ui/common/`, `folders/`):** Load via `LuxuryAssetSource` (`gpui::img(...)` / `svg(...)`) with crisp `@2x` DPI rendering.

---

## 3. Folder Rail, Dialog List & Sidebar Managers (`rail/`, `dialogs.rs`, Issue #2)

- [ ] **Dialog Row Geometry (`dialogs.style` / `luxurygram-rust/dialogs.rs`):**
  - `62 px` fixed row height, `46 px` avatar diameter (`avatar_corners` radius `0..=23`), `12 px` active/hover card radius (`LUXURY_WATCHER_CARD_RADIUS`).
  - Preserve Draft red badge (`#dd4b39`), muted vs active unread counter badge colors, pinned icon, online green dot, outgoing checkmark indicator, and search filter input (`<= 256` chars).
- [ ] **Issue #2 Sidebar & Filter Controls:**
  - **Fit All Folder Tabs (`GeneralToggles::FIT_ALL_FOLDER_TABS`):** Auto-scale/compact folder tabs inside `rail/mod.rs` so all user folders fit within available viewport height/width without scrollbar clipping when enabled.
  - **Dialog Filter Bar (`All` / `Unread` / `AdminsOnly`) & Top-Bar Quick Buttons:** Add `Administrators` filter button (`top_bar_admins`) showing chats/channels the user owns or administers, plus `Sort by Date` button (`Default`, `DateNewestFirst`, `DateOldestFirst`) while preserving pinned dialogs & Archive row placement at the top.
  - **Hidden Chats & Hidden Accounts (`Ctrl+H` / Keybind Manager):** Allow hiding specific chats or accounts from normal rails, with passcode protection awareness and hotkey/hidelist modal restoration.
  - **Account-Scoped Downloads Manager:** Dedicated `Downloads` sidebar view defaulting to `DownloadScope::ActiveAccount` with an `All Users` toggle (`DownloadScope::AllAccounts`) and category filter pills (`All`, `Compressed`, `Music`, `Video`, `Other`), plus sequential queue order, progress bars, pause/resume/cancel, and per-item `Clear Cache`.
  - **Per-Account Network Power-Off & Receive-Only Badges:** Surface clear status/controls in `rail/accounts_popover.rs` and titlebar so users can toggle per-account network power and Receive-Only state cleanly.

---

## 4. Timeline Feed, Compact Selection Toolbar & Context Menus (`timeline/`, Issue #6)

- [ ] **Virtualized Feed & Anchor Stability (`luxurygram-rust/feed.rs`):**
  - Preserve `ListAlignment::Bottom`, `FollowMode::Tail`, `fold_rekey_anchor` across `apply_rekey` / prepended history pages, and drop stale asynchronous history updates when switching dialogs or locking sessions.
  - Render inline badges for Channel (`channel`), Burnt (`burnt`), Deleted (`trash_bin`), Edited (`edited`), Service time pill (`luxuryServiceTimeBadge*`, `7x2 px` padding, `11 px semibold`), and rich `MediaMeta` payloads (`Photo`, `Video`, `Voice` with waveform, `VideoNote`, `Sticker`, `Document` card, `WebPage` preview card, album grids).
- [ ] **Issue #6 Item 1 — Persistent `Select Between` Range Extension:**
  - Selecting two messages and invoking `Select Between`, then selecting an additional message above the top or below the bottom of the existing selection, MUST extend the range automatically (until the `100`-message limit is reached) and MUST NEVER drop `Select Between` from the context menu or compact toolbar while `count > 1 && selection < limit`.
- [ ] **Issue #6 Item 2 — Compact Icon Selection Toolbar (`luxury_styles.style:384-425`, `history_view_top_bar_widget.cpp:195-219`):**
  - Replace text-labeled selection buttons with compact hover-tooltip icon buttons in exact order:
    1. Clear selection (`44 px`, `info/info_close`)
    2. Selected count (`14 px semibold`)
    3. Forward (`menu/forward`)
    4. Forward without quote / hide author (`menu/name_hide`)
    5. Forward without caption (`menu/caption_hide`)
    6. Message Shot (`menu/image`)
    7. Select messages between (`menu/select`, visible whenever `count > 1 && can_select_between`)
    8. Send now (`menu/send`, for scheduled queue items)
    9. Delete (`menu/delete`, hover accent = danger/attention red)
- [ ] **Top Chat Header Actions:** Show `top_bar_admins`, `top_bar_recent_actions`, search, `to_beginning`, and inspector toggle icons cleanly with tooltips (`350 ms` `LUXURY_TOOLTIP_DELAY`).
- [ ] **Context Menus (`context_menu.cpp:1258-1395` & Issue #2):**
  - **Forward Options submenu:** `Hide sender name(s)`, `Hide caption(s)` (respecting `CanHideForwardAuthor` / `HasDropForwardedInfoSetting` / caption presence).
  - **Forward to Saved Messages submenu:** `Forward`, `Hide sender name(s)`, `Hide caption(s)` (hidden when already inside Saved Messages).
  - Message actions: `Select Between`, `Message Shot`, `Translate`, `Copy Clean Link / Copy Text`, `Message Details`, `Repeat Message`, `Edit History`, `Read Until`, `Hide Message`, `Delete` / `Delete My Messages`, **`Clear Cache`** (deletes only app-managed `MediaCachePort` cache blobs for videos/files, never user-exported files).

---

## 5. Feature Modals, Composer & Full Settings Parity

- [ ] **Expanded Audio Player Modal (`expanded_player_box.cpp`, `luxury_styles.style:244-275`):**
  - Width `296 px` (`LUXURY_PLAYER_BOX_WIDTH`), `32 px` padding around clickable square album cover (`8 px` radius `LUXURY_PLAYER_COVER_RADIUS`; clicking cover saves a temp PNG and opens in Windows default image viewer via `open::that`; missing cover renders theme-tinted `nocover.svg`).
  - Centered `17 px semibold` title + `14 px` performer (`text_secondary`), scrub slider, left elapsed / right duration (`mm:ss`), centered `Previous` / `Play-Pause` / `Next` (`12 px` gap), **`Save Cover`** button, global `Space` key play/pause shortcut when focus is outside text inputs, and resume from saved playback positions.
- [ ] **Message Shot Modal (`message_shot_box.cpp`, `luxury_styles.style:35`):**
  - Live async preview panel (`22x10` padding), `Theme` selector row (`ThemeSelectorBox` opening cloud/embedded preset picker), toggles (`Show background`, `Show date`, gated `Show reactions`, gated `Show header decorations`, gated `Show colorful replies`, gated `Reveal spoilers`, always-present `Anonymous`), and bottom `Save` + `Copy` PNG actions with toast feedback.
- [ ] **Watcher Modal (`watcher_box.cpp`, `luxury_styles.style:156-243`):**
  - `520 px` width × `480 px` height (`LUXURY_WATCHER_WIDTH` × `LUXURY_WATCHER_VIEW_HEIGHT`), `All` / `Sessions` / `Events` (`38 px` tab bar), sort segmented control (`Newest` / `Oldest` / `Longest`, `32 px` height), Refresh spin button + Settings menu, `12 px` radius cards, pulsing live dot (`10 px` dot inside `16 px` halo) on open online sessions, compact timestamps with full-date hover tooltips, and `Clear History` confirm box with `Clear kept media files also` checkbox.
- [ ] **FunStat Profile Card & Modal Redesign (`329f27d12a`, `luxury_styles.style:291-383`):**
  - **Profile Inline Card (`funstat_profile_widget.cpp`):** Mount for **both** users and groups/channels; collapse to `0 px` (zero network traffic) unless FunStat is enabled AND an API key is configured. Show bordered `12 px` card with `PillTag` reputation/type badge (`14%` bg alpha, `38%` border alpha), cached tab summary + timestamp (`dd.MM HH:mm`), manual refresh button, and `Open Full FunStat` action.
  - **Full FunStat Modal (`funstat_box.cpp`):** `620 px` width (`400..560 px` height), pinned header banner (peer ID + `@username` + zero-credit live balance pill), 4-column wrapping tab grid (`kTabsPerRow = 4`, `30 px` pill height, `✓` cached / `⏳` loading markers: `Overview`, `Names`, `Usernames`, `Groups`, `Messages`, `Gifts`, `Stickers`, `CommonGroups` for users; `Info`, `Members` with `All`/`Admins`/`Premium`/`Today` chips for groups), inline filter box + paginated result rows (`10 px` radius) + action buttons (`34 px` primary, `28 px` secondary).
- [ ] **Media Lightbox Viewer (`LoadMediaViewer`):** In-app photo/media zoomable viewer modal (`Esc` / close button / Save / Clear Cache).
- [ ] **Composer & Bot Onboarding (`composer.rs`, `onboarding.rs`, `luxury_icons.style:29-39`):**
  - Composer toolbar icons (`attach`, `commands`, `emoji`, `voice`, `ttl`), IME multiline input, `@<user_id>` mention-by-ID popup/completion for peers without `@username`, and link tracking-param strip notification.
  - Add `Bot Token` (`@BotFather` `SubmitBotToken`) login tab to `onboarding.rs` alongside QR & Phone/2FA.
- [ ] **Complete 8-Tab Control Center & Settings Parity (`settings_{main,luxury,filters,general,appearance,chats,other,funstat,plugins}.cpp`):**
  - About header (`LuxuryGram Desktop v1.0.26` + embedded logo), Ghost + 64-account profile selector, Filters + live regex/Zalgo/dpaste/ShadowBan manager, General (Hotkeys/KeyBinds editor, Downloads account/sort defaults, Hidelist), Appearance (4 curated themes + `.tdesktop-theme` + 12 App Icons picker + live avatar-corners `0..23` / menu-radius `2..18` / bubble-radius `0..20` previews), Chats (Forward options, Message Shot, Clear Cache confirm, Audio resume), Other (VMess/VLESS/MTProto/WebSocket proxy editor, WebApp DPI loopback proxy, JSON Settings Export/Import + Auto-Backup to Saved Messages), FunStat Settings (enable toggle, masked key modal + Paste Key, base URL + Reset, live balance sync, Clear Cache), Plugins summary (`-noplugins` aware).

---

## 6. Rare Unicode Script Font Fallback (GitHub Issue #4)

Every text rendering surface (composer `LuxuryTextInput`, timeline message bubbles, dialog list titles/previews, inspector profile names, and modal headers) MUST resolve fallback fonts gracefully without rendering missing-glyph tofu boxes (`□`) or corrupting cluster shaping for:

- **Bamum Supplement:** `𖠋` (`U+1680B` — BAMUM LETTER PHASE-A MAEMBGBIEE)
- **Linear A:** `𐙚` (`U+1065A`)
- **Tai Tham Syllable + Combining Mark:** `ᨠᩧ` (`U+1A20 U+1A67`) and standalone `ᩧ` (`U+1A67`)
- **Combining/Complex Script Safety Controls:** Burmese (`မြန်မာ`), Tibetan (`བོད་ཡིག`), Hebrew (`עברית` with niqqud), Devanagari (`हिन्दी`), plus baseline Latin, Cyrillic (`Привет`), CJK (`日本語/中文`), and color Emoji (`🔥✨`).
- **Windows Fallback Chain Target (`style_core_font.cpp:346-356`):** Ensure GPUI's font system / text runs include Windows system fallbacks (`Segoe UI Historic`, `Sans Serif Collection`, `Segoe UI Symbol`, `Ebrima`, `Nirmala UI`, `Cambria Math`) after primary `Open Sans` / system font while preserving crisp Latin/Cyrillic line metrics and adding `gpui::TestApp` / `font_system` automated regression checks covering `𖠋`, `𐙚`, and `ᨠᩧ`.
