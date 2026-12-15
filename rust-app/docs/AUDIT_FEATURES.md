# LuxuryGram C++ / Qt Audit & Feature Parity Specification

> **Audit baseline:** branch `dev` at commit `329f27d12a` (`LuxuryVersionStr = "1.0.26"`, `LuxuryUpdateVersion = 1'000'026`, synchronized with upstream Telegram Desktop `AppVersion = 7005001` / `"7.5.1"`).
> **Target:** 100% Safe Rust (`#![forbid(unsafe_code)]`) + native GPUI desktop rewrite under `./rust-app` with behavioral parity, zero FFI/Qt leftovers, and parallelizable module boundaries.
> **Pending feature branches observed (not yet merged into `dev`):** `feat/links-cache-playback`, `feat/mention-id-proxy-ads`, `feat/network-speed-poweroff` (cataloged separately in Section 1.10 so authors can schedule or include them deliberately).

---

## 1. Complete Feature & Parity Matrix by Subsystem

### 1.1 Auth, Account & Multi-Account (`Main::Domain`, `Main::Account`, `Intro::*`, `Settings::*`)

| Feature | C++ Source Reference | Behavior & Parameters | Target Tier |
|---|---|---|---|
| Phone + SMS/Code/Call/Email login | `intro/intro_phone.*`, `intro_code.*`, `intro_email.*`, `intro_signup.*` | Country code input, code length/resend timer, TOS acceptance & signup first/last name | **P0** |
| QR Code Login | `intro/intro_qr.*` | `auth.exportLoginToken` polling & live QR matrix rendering; `SESSION_PASSWORD_NEEDED` transition to 2FA | **P0** |
| Cloud 2FA Password + Passkeys | `intro/intro_password_check.*`, `settings/cloud_password/`, `settings/settings_passkeys.*` | SRP (modpow SHA-256) 2FA check/setup, recovery email, hint, passkeys management | **P0** (check) / **P1** (manage) |
| Multi-Account Management | `main/main_domain.h`, `main/main_account.*`, `tray_accounts_menu.*` | `kMaxAccounts = 100`, `kPremiumMaxAccounts = 200` (`min(premiumCount + 100, 200)`), ordered accounts, active session switch, unread badges across accounts, per-window session isolation | **P1** |
| Multi-Profile & CLI Flags | `core/launcher.cpp`, `config.h` | `-workdir <dir>`, `-key <name>` (`gKeyFile` sanitization `[a-z0-9\-_]`), `-startintray`, `-autostart`, `-noupdate`, `-tosettings`, `-quit`, `-scale <pct>`, `-ghost`, `-noplugins`, `-debug`, `-testagent`, `-- <urls>` | **P0** (`-workdir`, `-key`, `-ghost`, `-noplugins`) / **P1** (rest) |
| Local Passcode Auto-Lock | `settings/settings_local_passcode.*`, `boxes/passcode_box.*`, `main/main_domain.cpp` | Global passcode lock screen, `WrongPasscodeTimeout = 1500` ms, auto-lock idle timer, pause active voice/round recording into draft on lock without wiping it | **P1** |
| Active Sessions & Privacy/Security | `settings/settings_active_sessions.*`, `settings/settings_privacy_security.*`, `settings/settings_blocked_peers.*` | Terminate sessions, TTL, privacy rules (last seen, phone, profile photo, forwards, calls, invites, bio, gifts), blocked users | **P1** |
| Test DC & Keys Destroyer | `mtproto/mtp_instance.h`, `main/main_account.cpp` | `Environment::Production` vs `Environment::Test`, `Mode::KeysDestroyer` on logout | **P0** (Prod) / **P2** (Test/Destroyer) |

---

### 1.2 MTProto, Network & Proxy (`mtproto/*`, `luxury/features/webapp_proxy/*`)

| Feature | C++ Source Reference | Behavior & Parameters | Target Tier |
|---|---|---|---|
| MTProto 2.0 Transport & DH Auth | `mtproto/mtproto_auth_key.*`, `mtproto_dh_utils.*`, `session_private.*` | 2048-bit DH key exchange, persistent & ephemeral media keys (`DcType::MediaCluster`), obfuscated2 64-byte prefix + abridged/intermediate/padded-intermediate framing, `gzip_packed`, container/ack/salt/bad_msg_notification | **P0** |
| Built-in DC Topology | `mtproto/mtproto_dc_options.cpp`, `mtproto_websocket_logic.cpp` | Prod DC 1–5 IPv4 (`149.154.175.50`, `149.154.167.51`, `149.154.175.100`, `149.154.167.91`, `149.154.171.5`) + IPv6 + DC 203; Test DC 1–3 (`149.154.175.10`, `149.154.167.40`, `149.154.175.117`) on port `443` | **P0** |
| Direct TCP + HTTP Fallback Racing | `mtproto/connection_tcp.*`, `connection_http.*`, `connection_resolving.*` | Concurrent connection racers per DC (`main` and `media`), IPv6 toggle, reachability reset | **P0** |
| Built-in WebSocket MTProto Transport | `mtproto/details/mtproto_websocket_logic.*`, `mtproto_websocket_socket.*`, `docs/ws-transport.md` | Modes `off` / `auto` (default) / `always`; `wss://kws{1..5\|203}[-1].web.telegram.org/apiws` (`/apiws_test`), pinned front `149.154.167.220:443`, `Sec-WebSocket-Protocol: binary`, mandatory SNI=Host, `-1` suffix for `MediaCluster` with single fallback without suffix; per-`(dc, media, test)` route memory & stall/cooldown ladders (`2s` TCP head start, `6s` WS handshake, `30s` ping, `10s` pong timeout, `30m` refused cooldown, `30s..15m` fail backoff, `5m..60m` direct re-probe, `2m..30m` TCP stall window); disabled when proxy enabled, special/CDN DC, or `KeysDestroyer`; 200-line `WsLog` ring | **P0** (`Auto`/`Off`/`Always` core) / **P1** (UI status & `WsLog` viewer) |
| Proxies (SOCKS5, HTTP, MTProto, WEB) | `mtproto/mtproto_proxy_data.*`, `mtproto/proxy_check.*`, `boxes/connection_box.*` | System proxy, disabled, or explicit SOCKS5 / HTTP / MTProto (`dd`/`ee` secret) / `WEB` proxy (`webAddress` + `webBasePath` stored in `user` field); proxy latency check, call-via-proxy flag, proxy rotation | **P0** (SOCKS5/HTTP/MTProto) / **P1** (WEB proxy + UI checks) |
| Local WebApp Proxy & DPI Bypass | `luxury/features/webapp_proxy/webapp_proxy.*`, `webapp_proxy_logic.*` | Persistent `127.0.0.1:<ephemeral_port>` HTTP/CONNECT tunnel for Mini Apps / IV / payments / location pickers; `kMaxSessions = 128`, `15s` connect, `120s` idle, `16 KiB` header cap; routes: `UpstreamSocks5`, `UpstreamHttp`, `DirectDpiBypass` (DoH `1.1.1.1/dns-query` & `8.8.8.8/resolve`, 512-entry DNS cache TTL 30–300s, fallback built-in IPs, TLS ClientHello split with 1 ms delay), `DirectPlain` for loopback; refuses tunneling to own port (`403`) | **P1** |
| Flood Wait & Rate Limiting | `mtproto/mtp_instance.h`, `api/api_errors.*` | Automatic `FLOOD_WAIT_N` parking vs `.handleFloodErrors()` propagation, `SLOWMODE_WAIT`, frozen account error detection | **P0** |

---

### 1.3 Chats, Folders & Dialogs (`dialogs/*`, `data/data_chat_filters.*`, `window/window_filters_menu.*`)

| Feature | C++ Source Reference | Behavior & Parameters | Target Tier |
|---|---|---|---|
| Virtualized Dialog List & Pinned | `dialogs/dialogs_widget.*`, `dialogs_main_list.*`, `dialogs_pinned_list.*`, `dialogs_row.*` | Unread counts (msgs/mentions/reactions), muted state, online dot, draft badge, typing/recording action preview, pinned dialogs, Archive folder slide | **P0** |
| Cloud Folders + Icons + Shareable Links | `data/data_chat_filters.*`, `ui/filter_icons.h`, `boxes/filters/edit_filter_*` | 30+ `FilterIcon` variants, custom emoji icons, include/exclude flags & peer lists, shareable folder invite links, reorder tabs | **P0** (list/switch) / **P1** (CRUD/invites) |
| Hide "All Chats" Tab | `luxury/luxury_settings.h` (`hideAllChatsFolder`) | Hides the `All Chats` tab without disturbing active folder selection or pinned slot math | **P1** |
| Hide Notification Counters & Taskbar Badge | `luxury_settings.h` (`hideNotificationCounters`, `hideNotificationBadge`) | Suppresses unread counter pills on folder tabs/rows and taskbar/tray unread badge on Win/macOS (updates multi-account dot immediately) | **P1** |
| Global & In-Chat Search | `dialogs/dialogs_search_*`, `dialogs/ui/dialogs_suggestions.*` | Tabs for Chats, Apps, Channels, Posts, Media; jump-to-date, from-user filter (`User Messages`), hashtag/cashtag search, `AutoSearchTimeout = 900` ms | **P0** (basic chat/msg search) / **P1** (tabs, filters, jump-to-date) |
| Forums, Topics & Monoforum Sublists | `data/data_forum*`, `data/data_saved_sublist.*` | Topic list + general topic (`kGeneralId`), topic icons, channel direct messages (monoforum sublists), replies view | **P1** |
| News Feed & Stories Strip | `api/api_news_feed.*`, `dialogs/dialogs_news_*`, `data/data_stories.*` | Recommended/channel News feed, top Stories bar, story viewer/posting/music/drafts; suppressed entirely when `disableStories` is true | **P1** (Stories/News) / **P1** (`disableStories` flag) |
| Peer Info, Profile, Common Groups, Similar Channels | `info/*`, `dialogs/ui/dialogs_suggestions.*` | User/Group/Channel/Bot profile inspector, Shared Media (Photos/Videos/Files/Audio/Links/Voice/GIFs), Saved Music cover row, Similar Channels (`collapseSimilarChannels` / `hideSimilarChannels` also hides in global search), `ShowPeerId` (`Hidden`/`Telegram API`/`Bot API`), peer DC & registration/creation/join date | **P0** (basic profile) / **P1** (Shared Media, Saved Music, Peer ID/DC/RegDate, Similar Channels) |
| Mutual Contact Indicator | `Telegram/Resources/icons/luxury/contacts_mutual*.png`, `boxes/peers/` | Mutual contact badge in contact lists | **P1** |

---

### 1.4 Timeline, Messages, Media, Albums, Stickers & Voice (`history/*`, `media/*`, `chat_helpers/*`)

| Feature | C++ Source Reference | Behavior & Parameters | Target Tier |
|---|---|---|---|
| Virtualized Chat Timeline & Grouping | `history/history.*`, `history_widget.*`, `history/view/history_view_list_widget.*` | Bidirectional infinite scroll (`PreloadHeightsCount = 3`), unread divider, date capsules, floating pinned bar, scroll-to-bottom + unread mentions/reactions jump buttons, album/grouped-media (`grouped_layout.*`) | **P0** |
| Rich Message Types | `history/history_item*`, `history/view/media/*` | Text + UTF-16 entities (bold, italic, underline, strike, spoiler, code, pre w/ syntax highlight, blockquote/collapsible, URL, text-URL, mention, mentionName, customEmoji, formattedDate), photos, videos, GIFs, documents, audio playlists, voice waveforms, round video notes, stickers (WebP, TGS/Lottie, WebM VP9), animated dice, polls/quizzes, checklists (`todolist`), contacts, locations/venues, invoices/paid media, Stars gifts/offers, rich pages (IV articles), web page previews | **P0** (text, photo, video, file, reply/forward, stickers) / **P1** (all remaining rich types, IV, polls, gifts, rich pages) |
| Reactions & Views | `history/view/reactions/*`, `api/api_who_reacted.*`, `api/api_views.*` | Reaction pills, custom emoji reactions, `showChannelReactions`/`showGroupReactions`/`showPrivateChatReactions` toggles, "Who reacted" list (filtered by shadow-ban/blocked), view & forward counters | **P0** (render/toggle) / **P1** (who-reacted, per-scope hides) |
| Selection & Compact Selection Toolbar | `config.h` (`MaxSelectedItems = 100`), `luxury_settings.h` (`disableChatSelectionLimit`, `compactSelectionToolbar`), `telegram_helpers.cpp` | Multi-message drag/click selection, unlimited selection toggle (`LuxuryMaxSelectedItems`), "Select messages between" (normalizing album leaders and migrated supergroups), compact icon-only selection toolbar (forward, hide sender, hide caption, Message Shot, select between, send now, delete) | **P0** (basic select) / **P1** (unlimited, select-between, compact toolbar) |
| Context Menu Luxury Actions | `luxury/ui/context_menu/context_menu.cpp` | Configurable per-item visibility (`Hidden`, `Visible`, `VisibleWithModifier` via Ctrl/Shift): Reactions panel, Views panel, Hide message (session-local), User Messages, Message Details (views, shares, ID, sent/edit/forward timestamps w/ seconds, file size >2GB safe, MIME via `Core::MimeTypeForName`, truncated filename copy, resolution, DC city/country, sticker/emoji pack owner ID), Repeat Message (`Shift+Repeat` sends without quote / preserves reply; rich pages stay rich for Premium), Translate, Edits History, Read Until, Expire/Burn TTL media, Add Filter from selection, Forward Variants (`Forward Options` & `Forward to Saved Messages`); plus Peer Menu: `Jump to beginning` (`2013-08-01`), `Open channel`, `Delete my messages` (batch 100 w/ jitter 500–1000 ms & flood-wait stop), `Watch Media`, `Shadow Ban` | **P1** |
| Media Viewer, Expanded Music Player & PiP | `media/view/*`, `luxury/ui/boxes/expanded_player_box.*`, `luxury/ui/utils/itunes_search.*` | Full-res photo/video zoom, video playback + speed/PiP, expanded audio player with embedded ID3/FLAC artwork or iTunes fallback cover, seek bar, Save Cover PNG, Spacebar play/pause when no text field focused | **P0** (basic viewer & audio play) / **P1** (PiP, expanded player, iTunes cover, Spacebar global control) |
| Sticker, GIF & Emoji Panels | `chat_helpers/emoji_list_widget.*`, `stickers_list_widget.*`, `gifs_list_widget.*` | `showOnlyAddedEmojisAndStickers`, `unlimitedRecentStickers`, `unlimitedFavedStickers` (server list + local overflow merge), Favorite sticker `Move to Front` (context menu + middle-click), send confirmations (`stickerConfirmation`, `gifConfirmation`, `voiceConfirmation`, `roundConfirmation`), `Send as sticker` conversion | **P0** (send stickers/GIFs) / **P1** (unlimited faves/recent, reorder, confirmations, send-as-sticker) |
| Voice / Round Recording & Self-Destructing Media | `history/view/controls/history_view_voice_record_bar.*`, `settings/settings_dictation.*` | Pause/resume/trim voice & round video drafts, view-once toggle, keep paused recording across passcode lock, speech dictation; view-once/timer media saved locally when `saveDeletedMessages` or watched | **P1** |
| Calls & Group Calls | `calls/*` | 1-to-1 voice/video calls, screen share w/ app audio, group voice chats/conferences, RTMP streams, participant volume sliders | **P2** |

---

### 1.5 Composer, Formatting & Drafts (`chat_helpers/*`, `history/view/controls/*`)

| Feature | C++ Source Reference | Behavior & Parameters | Target Tier |
|---|---|---|---|
| Rich Text Composer & Markdown/Shortcuts | `chat_helpers/message_field.*`, `ui/text/*` | Live formatting (`Ctrl+B/I/U/K/Shift+M/Shift+X/Shift+P`), quotes, spoilers, custom emoji, `@` mention & `/` command & `:` emoji autocomplete, paste long text as `.txt` file | **P0** |
| Cloud & Local Drafts | `data/data_drafts.*`, `history/history_streamed_drafts.*` | Local + cloud-synced text/reply/edit drafts per chat & topic, streamed drafts | **P0** |
| Reply, Edit, Forward & Pseudo-Reply to Deleted | `luxury/utils/telegram_helpers.cpp` (`prependPseudoReply`) | Replying to a locally retained deleted message automatically converts `replyTo` into a quoted Blockquote + Bold author + `MentionName` entity (100-char safe-cut with `…`), preventing `MESSAGE_ID_INVALID` across text, media, music, location/venue | **P0** (reply/edit/forward) / **P1** (pseudo-reply fallback) |
| Send Menu, Silent Send & Scheduling | `menu/menu_send.*`, `history/history_item_helpers.cpp` | Send now, Schedule message, Send without sound, Send when online, Paid Stars confirmation, `SendWithSound` (`ignoreGhostSilent`) to bypass Ghost silent default | **P0** (send/silent/schedule) / **P1** (`SendWithSound` override) |
| Composer Element Visibility & Popups | `luxury_settings.h` (`show*InMessageField`, `showAttachPopup`, `showEmojiPopup`) | Independent toggles for Attach, Commands, Auto-Delete (TTL), Emoji, Voice/Video, Gift, AI Editor buttons; disable hover popups for Attach & Emoji | **P1** |
| AI Compose Tones & Dictation | `data/data_ai_compose_tones.*`, `boxes/create_ai_*`, `ui/controls/compose_ai_button_factory.*` | Upstream 7.5.1 AI compose button & tone editor, voice-to-text dictation | **P2** |

---

### 1.6 AyuGram & LuxuryGram Signature Features (`Telegram/SourceFiles/luxury/`)

| Feature | C++ Source Reference | Behavior & Parameters | Target Tier |
|---|---|---|---|
| **Ghost Mode** (Per-Account & Global, Shift-Lock, Worker) | `luxury_settings.*`, `luxury_worker.*`, `api/*`, `data/data_stories.*`, `window/window_controller.cpp` | Global (`0`) or per-account (`uniqueId`, max 64) profiles. 5 packet switches (`!sendReadMessages`, `!sendReadStories`, `!sendOnlinePackets`, `!sendUploadProgress` incl. animated emoji taps, `sendOfflinePacketAfterOnline`) each individually Shift-click / Shift+Space lockable. `markReadAfterAction` vs `useScheduledMessages` (`+12s` base or `+ceil(1.2x)` on proxy, `+ceil(max(6, sizeMB*0.7))+1` for files; skipped on quick replies, welcome templates, TTL media, TON dice, ephemeral bot commands). `sendWithoutSound` (`Never`/`InGhostMode`/`Always`), `suggestGhostModeBeforeViewingStory` (restores exact prior flags & locks when story closes), `Local Read` vs `Server Read`, `LuxuryWorker` 3s idle-stopping offline sender, `-ghost` CLI override | **P1** |
| **Anti-Recall & Edit History** | `luxury/data/messages_storage.*`, `luxury_database.*`, `ui/message_history/*`, `data_session.cpp`, `telegram_helpers.cpp` | Retains deleted messages (incl. view-once/timer media with TTL cleared, forum topic IDs, channel admin clears, `saveForBots` opt-in, `saveDeletedMessagesEvenWhenLocked` opt-out) and pre-edit revisions (`saveMessagesHistory`). Rendered in-chat with `deletedMark` (default `🧹`) or icon, optional `semiTransparentDeletedMessages`, and `editedMark` / icon; excluded from Shared Media counts. Dedicated `MessageHistory` section w/ trigram FTS5 search, right-click `History` per message, clear per-chat/per-topic | **P1** |
| **Watcher & Watch Media** | `luxury/ui/watcher/*`, `luxury/features/watch/*`, `data_user.cpp`, `data_session.cpp` | Per-user Watcher modal: `All` / `Sessions` / `Events` tabs, `Newest` / `Oldest` / `Longest` sort, 5s auto-refresh (paused while pressed) + 1s active-session ticker, `+N earlier` counts, inline `Show more`. Records server-only `PresenceTracker` online/offline intervals (max 200), `WatchKind` 1–7 (`GiftSent`, `GiftReceived`, `NameChanged`, `UsernameChanged`, `PhotoUpdated`, `ReactionsChanged`, `MessageEdited`, max 200), plus merges deleted/edited messages. Per-chat `Watch Media` (`_watchedDialogs` max 4096) pre-fetches media up to `64 MiB`/file & `2 GiB` total in `pending/`, moves deleted attachments to `kept/`, clear-watcher prompt w/ optional kept-media deletion | **P1** |
| **Regex Filters & Shadow Ban** | `luxury/features/filters/*`, `ui/settings/filters/*`, `ui/boxes/import_filters_box.*` | ICU regex filters (`MULTILINE`, `CASE_INSENSITIVE`, `reversed`, per-dialog or shared + `RegexFilterGlobalExclusion`), `25 ms` time / `1 MiB` stack limit, memoized per-message cache, Zalgo/bidi text hiding (`filterZalgo` safe for Burmese/Tibetan/Hebrew/Indic), `Shadow Ban` (max 65536 IDs) & `hideFromBlocked`, JSON v2 import/export + `dpaste.com` upload, in-chat temporary "Show/Hide filtered messages" toggle, screen-reader filtering parity | **P1** |
| **Custom & Intelligent Forwarding** | `luxury/features/forward/*` | Snapshot + background sync forward (`intelligentForward` chunks native vs luxury; `forwardMessages` re-uploads all) for `noForwards` chats, deleted messages, view-once/TTL media, rich pages, polls, stickers, voice/round; skips failed items w/ `skipped N` progress bar, confirm-to-cancel, `Forward Options` & `Forward to Saved Messages` | **P1** |
| **Message Shot** | `luxury/features/message_shot/*`, `ui/boxes/message_shot_box.*`, `theme_selector_box.*` | Renders selected messages (incl. welcome messages) to PNG (Save / Copy w/ toast), toggles: Background, Date, Reactions, HeaderDecorations, ColorfulReplies, RevealSpoilers, Anonymous (`User 1`, `User 2`... no avatars/badges/ranks), embedded or cloud chat theme picker | **P1** |
| **Message & Chat Translation** | `luxury/features/translator/*` | Providers: `Telegram`, `Google` (`translateHtml`), `Yandex` (`tr.json/translate`), `Native` (OS). 500-entry LRU cache keyed by full text+entities+langs+provider; batch chat translation without Premium | **P1** |
| **JavaScript Plugins Sandbox** | `luxury/plugins/*`, `luxury/libs/quickjs/*`, `docs/plugins/ARCHITECTURE.md` | QuickJS-ng (`api=1`), 64 MiB RAM, 256 KiB stack, 250 ms/500 ms-in-5s CPU budget, 10 granular permissions + danger combination warnings, `IsMethodForbidden` + `HasPaidParam` + service chat `777000` + self-phone isolation, private-IP SSRF blocker on `lux.http.fetch`, GitHub installer w/ ETag, atomic `.staging` swap, `code.prev` rollback, `.starting` crash quarantine, `-noplugins`/Shift safe-mode, TL-to-JSON bridge (`api.tl`) | **P2** (Phase 2 plugin engine) / **P1** (if plugin runtime prioritized; note JS engine may use `rquickjs` or pure-Rust Boa/custom sandbox — see safe-Rust constraint!) |
| **FunStat OSINT Integration** | `luxury/features/funstat/*`, `ui/settings/settings_funstat.*` | Disabled unless `funStatEnabled` + JWT key set; auto-fetches only free summary + reputation on user/group profile cards; gated paid endpoints (full stats, name/username history, groups, paged messages, gifts, stickers, common groups, username usage, group info/members, global search) showing credit costs; persistent `tdata/luxury_funstat_cache.json` (8 MB max/entry, 7d paid / 1h free TTL) | **P1** |
| **Streamer Mode** | `luxury/features/streamer_mode/*`, `core/core_screenshot_protection.*` | Excludes ALL app windows (main, splash, media viewer, PiP, notifications, IV, menus, mini apps, payments, passport, export, calls, tooltips) from screen capture (`SetWindowDisplayAffinity` `WDA_EXCLUDEFROMCAPTURE` / Win10 <2004 `WDA_MONITOR`). Jointly tracked with screenshot protection (`excludedWithProtection`); screenshot protection disabled in 1-on-1 private chats | **P1** |
| **Ad/Clutter Removal & QoL Tweaks** | `luxury_settings.h`, `data/components/sponsored_messages.cpp`, `telegram_helpers.cpp` | `disableAds` (keeps ordinary account/custom suggestions), `disableStories`, `disableCustomBackgrounds` (per-chat wallpapers), `hidePremiumStatuses`, `disableOpenLinkWarning` (HTTP/HTTPS only; unsafe local schemes always blocked via `IsUnsafeExternalUrl`), `disableNotificationsDelay`, `localPremium` + `tg://emoji?id=` local rendering, `quickAdminShortcuts`, `channelBottomButton` (`Hidden`/`MuteUnmute`/`DiscussWithFallback`), `disableGreetingSticker`, `improveLinkPreviews` (`fixupx`/`kktiktok`/`vxreddit`/`kkclip`/`phixiv`), Spotify `open.spotify.com` -> `spotify:` URI handler, `luxury://` deep links (`resolveUser`, `resolveChat`, `luxury://settings?s=...`, `luxury://prefs`) | **P1** |

---

### 1.7 Local Encrypted Storage, Cache & Downloads (`storage/*`, `luxury/data/*`)

| Feature | C++ Source Reference | Behavior & Parameters | Target Tier |
|---|---|---|---|
| `tdata/` Encrypted Multi-Account Store | `storage/storage_account.*`, `storage_domain.*`, `details/storage_file_utilities.*` | AES-256-IGE encrypted descriptors with `LocalEncryptSaltSize = 32`; KDF: legacy PBKDF2-HMAC-SHA1 (`4000` iter w/ pwd, `4` w/o), PBKDF2-HMAC-SHA512 (`100,000` iter), and Argon2id (`64 MiB`, `1` lane, `4`/`8` time); stores `key_datas`, per-account `map`, `settings`, `usertag`, MTProto auth keys, local cache index; atomic lock-before-truncate compaction | **P0** (new native encrypted store; optional `tdata/` reader/migrator in P2) |
| LuxuryGram JSON Settings | `luxury/luxury_settings.*` | `./tdata/luxury_settings.json` (max `4 MiB`), atomic `QSaveFile`, 500 ms write coalesce, per-key `dropMismatchedKeys` repair + `.broken` preservation | **P0** (config loader) / **P1** (full schema) |
| `ayudata.db` SQLite WAL + FTS5 + LZ4 | `luxury/data/luxury_database.cpp`, `entities.h` | `./tdata/ayudata.db` (schema v3), WAL mode, 3000 ms busy timeout, `DatabaseQueue` single writer + thread-local read-only WAL connections (`32 MiB` cache, `256 MiB` mmap), `DialogMessageCounts`, `DeletedMessageFts` trigram FTS5 w/ 4-codepoint PUA dialog-scope tags, `LZ41` packing >= 128 B saving >= 16 B, backward-compatible 18 legacy `DeletedMessage` columns | **P1** |
| Media & Sticker Cache + Downloads | `storage/download_manager_mtproto.*`, `file_download*`, `file_upload.*`, `info/downloads/*` | Chunked MTProto CDN/DC file transfer (`128 KiB` download parts, `32..512 KiB` upload parts, up to 8 concurrent DC sessions, `16 * 128 KiB` download / `1 MiB` upload inflight per session), "Download Selected" includes cached round/voice/GIF/sticker media, Downloads manager tab, network-share 2s Save-As guard, `Watched Media` `pending/` & `kept/` | **P0** (basic download/upload & cache) / **P1** (Downloads panel, Watched Media, share-path timeout) |
| Chat Export | `export/*` | HTML/JSON chat export (text, media, date ranges) | **P2** |

---

### 1.8 Settings, Themes & L10n EN+RU (`settings/*`, `luxury/ui/settings/*`, `lang/*`)

| Feature | C++ Source Reference | Behavior & Parameters | Target Tier |
|---|---|---|---|
| Core Telegram Settings | `settings/sections/*` | My Account/Info, Notifications & Sounds, Privacy & Security, Chat Settings, Folders, Advanced (Data & Storage, Connection/Proxy, Auto-update, Experimental, System Integration), Language, Power Saving, Calls, Wallet/Stars/Premium/Business | **P0** (Proxy, Network, Storage, Language, Chat basics) / **P1** (Notifications, Privacy, Folders, Power Saving) / **P2** (Wallet/Business/Calls) |
| LuxuryGram Preferences Tree | `luxury/ui/settings/settings_*.cpp` | Root (`LuxuryMain`: logo, `LuxuryGram Desktop v1.0.26`, 8 categories, 4 GitHub links) -> `Ghost & Spy & Extra & Watched` (`settings_luxury`), `Filters` (`settings_filters` + `settings_filters_list` + `per_dialog_filter` + `edit_filter`), `General` (`settings_general`), `Appearance` (`settings_appearance`), `Chats` (`settings_chats`), `Other` (`settings_other`), `FunStat` (`settings_funstat`), `Plugins` (`settings_plugins`) | **P1** (all except Plugins) / **P2** (Plugins or P1 if scoped) |
| Visual Customization & Themes | `settings_appearance.cpp`, `settings_chats.cpp`, `luxury_logo.cpp`, `window/themes/*` | Built-in palettes (Day, Day Tinted, Night, Night Tinted, Night Green) + `.tdesktop-theme` / `.attheme` cloud themes, 12 app icons (`default`, `alt`, `discord`, `spotify`, `extera`, `nothing`, `bard`, `yaplus`, `win95`, `chibi`, `chibi2`, `extera2`), `avatarCorners` (`0..23` + `singleCornerRadius`), `menuRadius` (`2..18` scaled), `messageBubbleRadius` (`0..16`), `wideMultiplier` (`1.00..4.00`), `monoFont`, `materialSwitches`, `removeMessageTail`, `simpleQuotesAndReplies`, `hideFastShare`, `replaceBottomInfoWithIcons`, custom `deletedMark`/`editedMark` (max 64 chars), `semiTransparentDeletedMessages`, `compactSelectionToolbar`, Tray & Drawer element toggles, startup splash card | **P0** (core themes + basic customization) / **P1** (full Luxury appearance & previews) |
| L10n EN + RU + Cloud Language Packs | `Telegram/Resources/langs/lang.strings`, `luxury/luxury_lang.*`, `luxury_settings.cpp` (`LuxuryRussian`) | 681 `luxury_*` / `lng_luxury_*` EN keys + full RU dictionary (`LuxuryRussian::kRussianSettingsStrings`) + Telegram cloud language packs + plural rules (`zero`/`one`/`two`/`few`/`many`/`other` for RU); community `AyuGram/Languages` overlay bypassed for English and sanitized (`AyuGram` -> `LuxuryGram`), with LuxuryGram RU strings taking precedence | **P0** (EN+RU core strings) / **P1** (full 681 keys + cloud packs + plural rules) |
| Auto-Updater & Version Gates | `core/update_checker.cpp`, `core/version.h`, `storage/localstorage.cpp` | Polls `updates/current6` (`current4` legacy) every 8–16h, verifies RSA-4096 + SHA-256 signature against `UpdatesPublicKey`, compares against `LuxuryUpdateVersion` (`1'000'026`), launches `Updater` binary; canary channel support | **P1** (version check/prompt) / **P2** (self-update verify & replace) |

---

### 1.9 Performance & Multithreading Targets (`core/core_threads.*`, `luxury_database.cpp`, `CHANGELOG.md`)

| Target / Mechanism | Measured Baseline / Contract in C++ | Rust Rewrite Target |
|---|---|---|
| CPU-Aware Worker Budgeting | `Core::Threads::ComputeBudget`: `effective = perfLogical + effLogical/2`, `workers = max(1, effective - 1)` (1 core always reserved for UI thread); `clipThreads` `8..16`, `lottieRenderers` `1..8`, `streamingVideoDecode` `2..16`, `transcodeDecode`/`encoderThreads` `1..8`, `mtpFilePerDirection` `1..4` | Dedicated Tokio I/O runtime + Rayon CPU pool (`num_cpus - 1` logical, efficiency-aware if exposed) + bounded `flume` channels; **zero** blocking I/O, SQLite, regex, crypto, or media decode on GPUI render thread |
| SQLite / Local DB Read Latency | 100k-msg benchmark (`CHANGELOG 1.0.25`): paginated deleted reads **0.09 ms** (268x faster), forum topic reads **0.28 ms** (84x faster), Watcher refresh **0.36 ms** (83x faster), FTS5 trigram search **2.85 ms** EN / **7.88 ms** RU without blocking UI on concurrent writes | Lock-free read snapshots / WAL reader pool + in-memory SoA dialog/message index + trigram index or SQLite WAL (`rusqlite` / `redb` + trigram SoA); target **< 0.5 ms** paginated reads, **< 5 ms** substring search at 100k msgs |
| Startup & First-Paint Latency | Splash appears at ~1s on slow Debug builds; DB migration & filter regex compilation run off main thread (`initDatabase`) so main window shows immediately | Cold start to interactive GPUI window **< 300 ms** Release; DB open/migration & filter regex compilation strictly async off UI thread |
| Frame Pacing & Memory Discipline | Animation frames (Lottie/WebM) never copied/rounded on UI thread; filter cache warmed off-thread and gated by single `filtersEnabled()` fast-path check; settings save coalesced at 500 ms; Watcher list skips relayout on 1s duration tick | **60–120+ FPS** GPUI rendering via `ArcSwap` immutable UI snapshots + virtualized `uniform_list`; zero-copy `Bytes` media buffers; `CompactString` for short names/labels; SoA arrays for visible timeline & filter evaluation |

---

### 1.10 Staged Features on Unmerged `feat/*` Branches (Not Yet in `dev`)

Authors should treat these as **ready-to-include P1/P2 specs** (already designed, tested with Python/C++ regression fixtures, and documented in their branches):
1. **`feat/links-cache-playback`**:
   - **Link Tracking Stripping** (`link_tracking_logic.h`): strips `utm_*`, `fbclid`, `gclid`, `dclid`, `gbraid`, `wbraid`, `msclkid`, `yclid`, `igshid`, `igsh`, `mc_cid`, `mc_eid`, `_hsenc`, `_hsmi` globally; `si` on YouTube/YT Music/Spotify; `feature=share` on YouTube; `ref_src`, `ref_url` on X/Twitter; `s`, `t` on X/Twitter status links. Preserves other query params in order and `#fragment`. Default ON (`General -> Strip Tracking from Links`).
   - **Per-File Clear Cache** (`context_menu.cpp`): `Clear Cache` in media context menu cancels active download and purges memory bytes, media cache entry, streaming cache across qualities, and partial temp file (never deletes user-saved files). Shown only when local cached data exists.
   - **Remember Playback Position for All Media**: removes upstream 1-min video / 20-min audio threshold; resets to 0 on completion. Default ON (`General -> Remember Playback Position for All Media`).
2. **`feat/mention-id-proxy-ads`**:
   - **Never Show Proxy Sponsored Chats** (`promo_suggestions.cpp`): drops promo peers lacking `psa_type` before `setTopPromoted` (keeps suggestions/custom suggestions/birthdays; PSA stays behind `disableAds`).
   - **Mention Known Users by `@<user_id>`** (`field_autocomplete.cpp`, `edit_participants_box.cpp`): typing `@123456` offers loaded users with valid `accessHash` and inserts a `MentionName` entity; adds `Mention` to group member lists (writable threads/open topics only) and sender context menus in groups (preserving edits draft).
3. **`feat/network-speed-poweroff`**:
   - **Opt-In Network Speed Boost** (`networkSpeedBoost`, default OFF, `Other -> Network`): doubles download sessions per DC (8 -> 16) and inflight per session (`16*128 KiB` -> `32*128 KiB`, 2 MiB), doubles upload sessions (8 -> 16) and inflight (`1 MiB` -> `2 MiB`), halves upload interval, uses `512 KiB` upload parts for files >= 1 MiB. Live-toggled without restarting transfers.
   - **Per-Account Network Power-Off**: persists turned-off user IDs, stops all MTProto connections for that account (`Account turned off`), queues requests until re-enabled, borrows an active matching-mode account for proxy checks (or shows `untested` if all accounts are off).

---

## 2. Explicit Behavioral Invariants, Branding Rules & Edge Cases

### 2.1 LuxuryGram Product Identity & Compatibility Boundaries (from `AGENTS.md`, `VERSIONING.md`, `config.h`, `version.h`)
1. **User-Facing Identity**: All visible titles, About dialogs, crash reports, settings, update buttons (`Update LuxuryGram`), tray tooltips, Windows AppUserModelID (`LuxuryGram.LuxuryGramDesktop`), shortcuts (`LuxuryGram.lnk`), URL scheme registration, and logs MUST use **LuxuryGram** (`LuxuryVersionStr = "1.0.26"`).
2. **Compatibility-Critical Retained Identifiers**:
   - **Local storage compatibility**: `./tdata/ayudata.db` path, `DeletedMessage` legacy 18 columns (never `ALTER TABLE DROP COLUMN` on multi-million-row tables!), and `AppVersion = 7005001` (`7.5.1`) internal migration tags stay compatible if reading/migrating legacy profiles.
   - **Update counter separation**: Update comparison MUST use `LuxuryUpdateVersion` (`1'000'026`), NEVER upstream `AppVersion` (`7005001`). Update feed URLs point to `https://github.com/GofMan5/LuxuryGram/releases/download/updates/current6` (and `current4`), verified with RSA-4096 + SHA-256 against `UpdatesPublicKey`. Unsigned packages must be rejected unconditionally.
   - **Removed AyuGram telemetry**: NEVER contact `update.ayugram.one`, `api.exteragram.app`, or render AyuGram/exteraGram donation screens or supporter badges.
   - **Upstream links & attribution**: Preserve GPLv3 + OpenSSL linking exception, `NOTICE.md`, `LEGAL`, and AyuGram/tdesktop upstream credits.
   - **Telegram API keys**: Never hardcode or commit production `api_id`/`api_hash`; require compile-time/env injection (`TDESKTOP_API_ID`, `TDESKTOP_API_HASH`) with clean build diagnostics.
   - **Windows shortcuts**: Never overwrite user-customized shortcuts or AyuGram's shortcuts when applying an app icon; only rewrite LuxuryGram-owned `.ico`/`.lnk` files when the icon bytes actually change.

### 2.2 Critical Behavioral Invariants & Edge Cases to Preserve
1. **Ghost Mode Invariants**:
   - **Never send accidental receipts or typing**: When `!sendReadMessages`, opening chats, channel DMs (admin side), forum topics, or running `Local Read` must NOT emit `readHistory`, `readMentions`, `readReactions`, `readMessageContents`, or `getMessagesViews(increment=true)` (pass `increment=false`). Animated emoji taps in private chats must NOT send typing/watching packets when `!sendUploadProgress`.
   - **Story Ghost Prompt Restoration**: When `suggestGhostModeBeforeViewingStory` turns Ghost Mode on for a story, closing the story (even if expired, deleted, or account logged out) MUST restore the original account's exact prior flags and locks—never blindly re-enabling every packet type.
   - **Ghost Scheduling Exclusions**: `applyGhostScheduling` MUST NEVER add `schedule_date` to quick replies (`shortcutId`), welcome templates (`welcomeTemplate`), view-once/timer media (`ttlSeconds > 0`), TON stake dice, or ephemeral bot commands/contacts/locations.
   - **Silent Send & Override**: `SendWithoutSound` (`InGhostMode` or `Always`) applies to bot attach-menu mini-app sends too. `SendWithSound` explicitly sets `ignoreGhostSilent`, EXCEPT when channel silent-posts or support-mode silence mandate silence (in which case don't offer `SendWithSound`).
   - **Lock & CLI Guarantees**: Shift-click/Shift+Space locks protect individual Ghost options from the master Ghost toggle. `-ghost` CLI applies restrictions immediately even if `luxury_settings.json` is missing, corrupt, or exceeds 64 accounts. `LuxuryWorker` must stop its 3s timer when no account owes an offline packet.
2. **Anti-Recall, Edit History & Watcher Invariants**:
   - **Zero false deletions & empty-text protection**: `isMessageSavable` checks `passcodeLocked && !saveDeletedMessagesEvenWhenLocked`, requires non-empty `originalText` or `notificationText` (never mark a row deleted on screen if storage will drop it), lets per-chat `Watch Media` override global `saveDeletedMessages`, and respects `saveForBots` for bot chats.
   - **View-Once / Timer Media Retention**: When savable, opening/burning TTL media clears `ttlDestroyAt` locally, retains the media, updates the media viewer text (never showing "expires in 0 seconds"), and excludes deleted messages from profile Shared Media tabs & counts.
   - **Forum Topic Persistence**: Deleted messages in forums store real `topicId` (`isForum() ? topicRootId : 0`) even if the topic wasn't opened yet; queries return `(topicId = ? OR topicId = 0)` so legacy topicless rows remain visible, while clearing one topic leaves `topicId = 0` rows intact for sibling topics.
   - **Sync Edit Probing**: `hasRevisions()` must see newly recorded edits immediately on right-click via an in-memory pending set without blocking the UI thread on SQLite WAL checkpoints.
   - **Watcher Continuity & Cap Discipline**: `PresenceTracker` accepts ONLY genuine server `MTPUserStatus` updates (never `+30s` incoming-message guesses). Connection loss, MTProto session resets, and system sleep/clock jumps across ALL signed-in accounts break interval continuity (`unknown start` / open end) rather than fabricating one giant session. Stale `was_online < *start` snapshots never close newer sessions. Same-second events keep insertion order (`fakeId`).
   - **Watched Media Isolation**: Stored filenames use `v2_<sessionId>_<dialogId>_<msgId>_<mediaId>_<nonce>.<ext>`, preventing cross-account/cross-chat collisions on clear. Clearing one account's watched chat cancels only its pending fetches and preserves another account's files.
3. **Filters, Security & Rendering Invariants**:
   - **Self & 1-on-1 Exemption**: Outgoing messages (`item->out()`) are never hidden by regex filters; 1-on-1 dialogs with a blocked user never hide messages inside that chat (`from->id != history->peer->id`).
   - **Accessibility & Search Consistency**: Filter-hidden messages and previews MUST be hidden from screen readers, chat-list accessibility cells, and dialog previews, not just visually in the timeline.
   - **Regex & Zalgo Safety**: ICU regex matching enforces `25 ms` time / `1 MiB` stack budgets per evaluation; timed-out evaluations are cached as unfiltered so scrolling doesn't re-burn 25 ms per frame. `filterZalgo` only runs its regex if codepoints `>= U+0300` or bidi isolates exist, and preserves legitimate 3–5 mark clusters in Burmese, Tibetan, pointed Hebrew, and Devanagari.
   - **Safe UTF-16/UTF-8 Slicing**: Truncations (marks, quotes, filenames, filter toasts, plugin fields) MUST use surrogate-pair / UTF-8-codepoint-boundary-safe cutting (`safeCutPosition`) so emojis never turn into `?` or replacement boxes.
   - **URL Safety**: `disableOpenLinkWarning` skips prompts ONLY for `http:`/`https:`. `IsUnsafeExternalUrl` unconditionally blocks local/dangerous schemes (`file:`, `smb:`, `nfs:`, `cifs:`, `webdav:`, `search-ms:`, `shell:`, `javascript:`, `vbscript:`, `ms-*`, single-letter Windows drive paths).
   - **Streamer Mode Joint Exclusion**: `excludedWithProtection(window, protection)` combines `streamerMode || protection` so closing a view-once viewer never clears capture exclusion while Streamer Mode is active, and applies to every auxiliary window/menu/tooltip.
   - **Settings & DB Resilience**: Never wipe a corrupt `luxury_settings.json` or `ayudata.db` silently—preserve `.broken` / timestamped DB+WAL+SHM backups and disable overwriting on rescue failure.
4. **Plugin Sandbox Invariants**:
   - Never expose `auth.*`, `wallet.*`, `smsjobs.*`, `initConnection`, `invoke*`, account security/password/passkey/WebView/bot-grant methods, paid-Stars params (`HasPaidParam`), user `777000` (service chat, in any number/float/string/48-bit masked form), or the user's own phone number.
   - Consent is cryptographically/byte-bound to the exact `plugin.json` reviewed; widening permissions or network hosts forces re-consent.
   - `lux.http.fetch` blocks private/loopback/CGNAT/link-local/NAT64 IPs (both literal and post-DNS), strips `Authorization`/`Cookie`/`Proxy-*`/`Host` on cross-origin redirects, and enforces `10 MiB` / `30s` idle / `120s` total limits.

---

## 3. Prioritized Implementation Tiers & Parallel Author Boundaries

To let multiple Rust engineers work concurrently without touching shared files, split `./rust-app` into strict Clean/Hexagonal workspace crates (`crates/domain`, `crates/mtproto`, `crates/storage`, `crates/core`, `crates/plugins`, `crates/ui`, `crates/app`, `crates/xtask`) with **all cross-crate contracts frozen in `crates/domain` first**.

### Tier P0 — Core Messaging, MTProto & GPUI Shell (Shippable E2E Client)
*Goal: Login, connect over Direct TCP or built-in WebSocket, list chats/folders, read & send messages/media, encrypted local session storage, responsive GPUI 3-column shell.*

1. **`crates/domain` (Shared Contract — Freeze Early)**:
   - Strong newtypes (`AccountId`, `PeerId`, `MsgId`, `TopicId`, `DcId`), `Entity`/`RichText`, `MessageRecord`, `DialogSummary`, `FolderSpec`, `ProxyConfig`, `WsTransportMode`, `CoreCommand`, `CoreEvent`, `UiSnapshot`, `DomainError` (`thiserror`).
2. **`crates/mtproto` (Author A — Pure-Rust Protocol)**:
   - MTProto 2.0 DH auth + AES-IGE + obfuscated2 framing, DC topology (Prod 1–5/203 + Test 1–3), `ProxyConfig` (SOCKS5, HTTP, MTProto), built-in WebSocket MTProto transport (`wss://kws*.web.telegram.org/apiws`, `-1` media cluster, `WsRouteTable` route memory & stall/cooldown state machine), FloodWait handling.
3. **`crates/storage` (Author B — Pure-Rust Encrypted Persistence)**:
   - Encrypted multi-account session & auth-key vault (Argon2id + ChaCha20-Poly1305 or AES-256-IGE), media disk cache, atomic JSON config store (`luxury_settings.json` schema + `.broken` rescue & per-key repair), coalesced async saver.
4. **`crates/core` (Author C — Multithreaded Engine)**:
   - Multi-runtime orchestrator (Tokio I/O + Rayon CPU pool w/ `Core::Threads` topology budget leaving 1 core for UI), `flume` command/event bus, `ArcSwap` immutable UI snapshots, Auth state machine (Phone, Code, QR, 2FA SRP), Dialogs/History sync & pagination, Drafts, Sending text/photos/files/albums, Basic search.
5. **`crates/ui` + `crates/app` (Author D — GPUI Shell)**:
   - `mimalloc`, `tracing`, CLI flags (`-workdir`, `-key`, `-ghost`, `-noplugins`, `-scale`), ThemePalette (Night/Day/Luxury Obsidian Gold) + live switching, Auth screen, custom frameless titlebar + connection status pill, folder rail, virtualized `uniform_list` dialogs & chat timeline, message bubbles (text entities, replies, forwards, photos, files, stickers), rich composer + formatting shortcuts, basic Settings & About (`LuxuryGram Desktop v1.0.26`).

### Tier P1 — Full LuxuryGram Signature Features, Media, Search & Multi-Account
*Goal: 100% parity with LuxuryGram 1.0.26 user features (plus staged `feat/*` enhancements).*

1. **Ghost Mode & Worker (`crates/core/src/ghost/`)**:
   - Per-account + global Ghost profiles (64-account cap), 5 Shift-lockable flags, `LuxuryWorker` idle-stopping offline sender, `markReadAfterAction` vs `useScheduledMessages` (with all exclusions), `SendWithoutSound` + `SendWithSound`, Story ghost prompt + exact flag/lock restoration, `Local Read` & `Read Until`.
2. **Anti-Recall, Edit History & Watcher DB (`crates/storage/src/ayudata/` + `crates/core/src/watcher/`)**:
   - SQLite WAL + thread-local reader pool (or native `redb`/SoA + trigram index w/ `ayudata.db` migration importer), `LZ41` packing, trigram FTS5 PUA dialog-scoped search, `DialogMessageCounts`, `PendingRevisions` sync probe, view-once/timer local preservation, Shared Media exclusion, pseudo-reply conversion on reply to deleted, `PresenceTracker` + `PairOnlineSessions` + `WatchEvent` 1–7, `Watch Media` (`64 MiB`/`2 GiB` `pending/` -> `kept/` isolated by `v2_` naming).
3. **Filters, Shadow Ban, Zalgo & Custom Forwarding (`crates/core/src/filters/`, `crates/core/src/forward/`)**:
   - Regex filter engine (`25 ms`/`1 MiB` guard, `reversed`, shared + per-dialog + exclusions), JSON v2 import/export + `dpaste.com`, Shadow Ban + `hideFromBlocked` (with accessibility boundary parity), `filterZalgo` (preserving Burmese/Tibetan/Hebrew/Indic), `intelligentForward` & `forwardMessages` chunked background pipeline + `Forward Options` / `Forward to Saved Messages`, `Delete my messages`, `Select messages between`.
4. **Media, Voice, Message Shot, Translator, FunStat, WebApp Proxy & Streamer (`crates/core/src/media/`, `crates/ui/src/`)**:
   - Expanded music player (ID3/FLAC cover + iTunes search + Save PNG + global Spacebar), Video viewer + PiP, Voice/Round recording w/ lock-persisted draft, Message Shot PNG renderer + anonymity + theme picker, Google/Yandex/Telegram/Native translator w/ 500-LRU cache, FunStat client + `luxury_funstat_cache.json` + Profile card + Report modal, WebApp loopback proxy w/ DoH & TLS ClientHello splitting, Streamer Mode (`SetWindowDisplayAffinity` per-window joint with screenshot protection), 12 App Icons + Avatar/Menu/Bubble radius + Wide Multiplier + Monospace font + Drawer/Tray/ContextMenu/MessageField element toggles, Multi-Account switcher (100/200 cap), full EN+RU L10n (681 keys + plural rules).
5. **Staged `feat/*` Items**:
   - Tracking param stripper, per-file `Clear Cache`, remember playback position for all media, `@<user_id>` mentions, proxy sponsor ad removal, `networkSpeedBoost` (up to 16 DC sessions), per-account network power-off.

### Tier P2 — Plugins Sandbox, Calls, Auto-Updater, PGO, Benchmarks & Differential Parity
*Goal: Ecosystem extensibility, secondary upstream surfaces, release-grade optimization, and automated verification.*

1. **JavaScript Plugin Sandbox (`crates/plugins`)**:
   - Pure-Rust JS engine (e.g., `boa_engine` or pure-Rust QuickJS port — no C FFI if `#![forbid(unsafe_code)]` applies workspace-wide), CPU/RAM/timer/queue/inflight quotas, 10 permissions + consent byte-pinning, `IsMethodForbidden` + `HasPaidParam` + `777000`/phone stripping, SSRF IP blocker, TL-to-JSON bridge (`api.tl`), GitHub installer + `.staging`/`code.prev`/`.starting` recovery.
2. **Secondary Upstream Surfaces**:
   - 1-to-1 & Group Calls / Conferences / RTMP, HTML Bot Widgets & Mini Apps WebView integration, Telegram Business / Stars / Wallet / Gifts auction & crafting, Chat Export (HTML/JSON), AI Compose & Dictation, Legacy `tdata/` AES-IGE importer.
3. **Auto-Updater & Canary Channels**:
   - `current6` feed poller, pure-Rust RSA-4096 PKCS#1 v1.5 / PSS SHA-256 verifier against `UpdatesPublicKey`, `LuxuryUpdateVersion` comparator, atomic `Updater` handoff.
4. **Verification, Benchmarks & LLVM PGO (`crates/xtask`, `benches/`, `tests/`)**:
   - 1-to-1 ports of `tools/tests/*` regression suites (`ws_transport`, `link_tracking`, `clear_cache`, `playback_position`, `mention_by_id`, `account_power_off`, `network_speed_boost`, `filters`, `zalgo`, `watcher`, `plugin_permissions`).
   - `proptest` invariants (UTF-8/UTF-16 safe cutting, `LZ41` roundtrip, `PresenceTracker`, `EncodeDialogScopeTag` FTS5 scoping, `WsRouteTable` state machine).
   - `criterion`/`divan` benchmarks matching or beating C++ 100k-msg targets (`<0.09 ms` pagination, `<3 ms` FTS search, `<300 ms` startup, `<16 ms` 60Hz / `<8 ms` 120Hz frame budget).
   - Differential A/B parity tests + 3-step LLVM PGO (`profile-generate` -> representative workload -> `llvm-profdata merge` -> `profile-use -Ctarget-cpu=native`) + `fat` LTO release binaries.
