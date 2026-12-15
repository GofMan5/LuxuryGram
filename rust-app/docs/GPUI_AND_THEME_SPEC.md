# LuxuryGram Pure-Rust + GPUI UI & Theme Specification

> **Scope & Evidence Basis:** This specification defines the native GPUI desktop interface and visual design system for the pure-Rust LuxuryGram rewrite in `./rust-app`. Every GPUI API signature and behavioral constraint in **Section 1** is verified directly against the prior `luxurygram-rust` branch (`rust/apps/luxurygram-shell/src/*`, `rust/docs/MAPPING.md`, `rust/docs/GPUI-CUTOVER.md`, `rust/docs/DECISIONS.md`) and the pinned local Cargo registry sources (`gpui-ce = 0.3.0`, `gpui_ce_platform = 0.3.0`, `gpui_ce_windows = 0.3.0`). Every LuxuryGram metric, color token, and feature surface in **Sections 2–3** is grounded in the C++ fork (`Telegram/SourceFiles/luxury/`, `Telegram/lib_ui/ui/colors.palette`, `Telegram/Resources/*.tdesktop-theme`, `Telegram/Resources/art/luxury/`, `Telegram/Resources/icons/luxury/`).

---

## 1. Verified GPUI-CE 0.3.0 API Idioms & Engineering Constraints

### 1.1 Crate Pinning, Entry Point, & Prelude

In `luxurygram-rust` (`rust/apps/luxurygram-shell/Cargo.toml`), GPUI is pinned to exact matching versions and aliased to standard names:

```toml
gpui = { package = "gpui-ce", version = "=0.3.0" }
gpui_platform = { package = "gpui_ce_platform", version = "=0.3.0" }
```

- **Important note (ADR-008):** Official docs sometimes cite stale `0.2`/`0.1` pairs; `gpui-ce = "=0.3.0"` and `gpui_ce_platform = "=0.3.0"` are the verified compatible pair on Windows MSVC.
- **Application lifecycle (`main.rs`):**
  ```rust
  gpui_platform::application()
      .with_quit_mode(gpui::QuitMode::LastWindowClosed)
      .run(move |cx: &mut gpui::App| {
          // Initialize globals, key bindings, theme state, and open primary window
      });
  ```
- **Standard prelude (`gpui::prelude::*`):** Exports `AppContext as _`, `BorrowAppContext`, `Context`, `Element`, `InteractiveElement`, `IntoElement`, `ParentElement`, `Refineable`, `Render`, `RenderOnce`, `StatefulInteractiveElement`, `Styled`, `StyledImage`, `TaskExt as _`, `VisualContext`, and `util::FluentBuilder`.

### 1.2 Ownership, Reactive State, & Core-to-UI Bridge (`App`, `Context<Self>`, `Entity<T>`, `Window`)

- **Stateful views (`Render`) vs. stateless components (`RenderOnce`):**
  - Stateful views hold model state and implement `Render`:
    ```rust
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    ```
    Never mutate application state inside `render`, because GPUI may call or skip `render` across frames.
  - Reusable leaf widgets/badges/cards derive `IntoElement` and implement `RenderOnce`:
    ```rust
    #[derive(IntoElement)]
    struct BadgeChip { /* ... */ }
    impl RenderOnce for BadgeChip {
        fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement { /* ... */ }
    }
    ```
    Use `.into_any_element()` when conditional branches return different concrete element types.
- **Entity lifecycle & notifications:**
  - Create entities via `cx.new(|cx: &mut Context<T>| ...)` (`AppContext::new`).
  - Mutate via `entity.update(cx, |state, cx| { ... cx.notify(); })`.
  - Observe changes reactively via `cx.observe(&entity, |this, entity, cx| ...)` or typed events via `impl EventEmitter<MyEvent> for MyEntity {}`, `cx.emit(evt)`, and `cx.subscribe(&target, |this, emitter, evt, cx| ...)`.
  - Hold `Subscription` values on the owning entity (cancelled on `Drop`).
  - Listeners on interactive elements must use weak handles via `cx.listener(|this, event, window, cx| ...)` to prevent `Rc` reference cycles.
- **Snapshot & Threading Discipline (Critical Lesson from `luxurygram-rust`):**
  - **Never clone large collections inside `render()`:** In `luxurygram-rust` (`rust/docs/PROGRESS.md`), cloning a 100k-message `Vec` per frame caused 240k allocations and **27.3 ms/frame**; switching to `Rc<Vec<Message>>` (or `Arc<[Message]>` / `ArcSwap` immutable snapshots from `crates/core`) dropped frame time to **152–424 µs/frame**.
  - **No blocking I/O or locks on the GPUI foreground thread:** In `luxurygram-rust` (`history_bridge.rs`), cross-thread delivery polled an `mpsc::Receiver` every 33 ms. For the pure-Rust rewrite in `./rust-app`, replace polling with an async multi-producer channel (`flume` or `async_channel`) awaited directly inside a foreground `cx.spawn(async move |weak_view, cx| ...)` loop, waking immediately on core events with zero polling latency.
  - **Drop-canceling `Task<R>`:** Dropping a `Task` cancels its future. Store active `Task`s (e.g., debounced search, media decode, or history fetch) on the owning entity to auto-cancel stale work on chat switch, or explicitly `.detach()` / `.detach_and_log_err(cx)` long-lived event pumps.
  - **Global Theme/State Access:** Replace `luxurygram-rust`'s `static THEME: RwLock<Option<Theme>>` with GPUI's typed `Global` trait (`cx.set_global(ThemeState::new(...))`, `cx.global::<ThemeState>()`, `cx.observe_global::<ThemeState>(...)`) so theme switches trigger deterministic re-renders without `RwLock` poisoning risks.

### 1.3 Virtualized Lists & Scrolling (`list`, `uniform_list`, `ScrollHandle`)

GPUI-CE 0.3.0 provides two distinct virtualization primitives plus manual scroll tracking:

1. **Variable-Height Chat Timeline — `list()` + `ListState` (Observed in `feed.rs`):**
   - Ideal for message feeds with variable bubble heights, replies, media cards, and date headers.
   - Initialization:
     ```rust
     let list_state = ListState::new(messages.len(), ListAlignment::Bottom, px(240.0));
     list_state.set_follow_mode(FollowMode::Tail);
     ```
   - `ListAlignment::Bottom` anchors the timeline at the newest message; `FollowMode::Tail` keeps the bottom pinned as new messages stream in and automatically pauses when the user scrolls up.
   - **Scroll-to-Bottom & Anchor Preservation (`feed.rs:1120–1160`):**
     - Check `list_state.is_following_tail()`; capture `let mut top = list_state.logical_scroll_top();`.
     - Map `anchor` across server-assigned IDs (`rekeys`) using `rekeys.iter().fold(id, |acc, &(old, new)| if acc == old { new } else { acc })`.
     - Restore via `list_state.scroll_to(top)` when not following tail, or `list_state.scroll_to_end()` + `list_state.set_follow_mode(FollowMode::Tail)` on the floating Scroll-to-Bottom button (`End` shortcut).
     - Prefer incremental `list_state.splice(old_range, new_count)` and `list_state.remeasure_items(range)` for live edits/appends instead of `list_state.reset(len)` whenever possible.
     - Use `list_state.scroll_by(px(delta))` and `list_state.set_scroll_handler(...)` (`ListScrollEvent`) to toggle the floating "Jump to bottom" FAB and preload older pages.

2. **Fixed-Height Rows & Grids — `uniform_list()` + `UniformListScrollHandle` (Verified in `gpui-ce 0.3.0/src/elements/uniform_list.rs`):**
   - Better than `list()` whenever all rows share uniform height (e.g., 62 px dialog rows in `DialogList`, `Ctrl+K` command palette results, shared-media grid rows, emoji/sticker picker rows, watcher log entries).
   - Signature:
     ```rust
     uniform_list("dialogs", count, move |range: Range<usize>, window, cx| {
         range.map(|ix| render_dialog_row(ix, ...)).collect::<Vec<_>>()
     })
     .track_scroll(&self.scroll_handle)
     .size_full()
     ```
   - Supports `UniformListScrollHandle::new()`, `scroll_to_item(ix, ScrollStrategy::{Top, Center, Bottom, Nearest})`, `scroll_to_item_strict(...)`, and `.y_flipped()`.

3. **Non-Virtualized Scroll Containers — `ScrollHandle` (`gpui-ce 0.3.0/src/elements/div.rs`):**
   - For bounded views like the Right Inspector Profile, Control Center panels, or Composer attachment strips:
     ```rust
     let scroll = ScrollHandle::new(); // stored on view struct
     div().id("inspector-scroll").overflow_y_scroll().track_scroll(&self.scroll)
     ```
   - Exposes `.offset() -> Point<Pixels>`, `.max_offset() -> Point<Pixels>`, `.top_item()`, and `.bottom_item()`.

### 1.4 Typography & Color System (`FontWeight`, `StyledText`, `rgba`, `hsla`)

- **`FontWeight` (`gpui-ce 0.3.0/src/text_system/font_weight.rs`):**
  - Newtype `FontWeight(pub f32)` with constants `THIN` (100), `EXTRA_LIGHT` (200), `LIGHT` (300), `NORMAL` (400), `MEDIUM` (500), `SEMIBOLD` (600), `BOLD` (700), `EXTRA_BOLD` (800), `BLACK` (900).
  - Applied via `.font_weight(FontWeight::SEMIBOLD)` on `div()` or inside `HighlightStyle`.
  - Root font inheritance observed in `theme.rs`: apply `.font_family(...)` and `.text_size(px(...))` on the root view container so descendants inherit cleanly while leaf badges override with `.text_xs()`, `.text_size(px(11.0))`, etc.
- **Rich Text (`StyledText`, verified in `feed.rs` & `MAPPING.md`):**
  - `StyledText::new(SharedString::from(text)).with_highlights(sorted_non_overlapping_byte_ranges)`.
  - `HighlightStyle` supports `color`, `background_color`, `font_weight`, `font_style` (`FontStyle::Italic`), `underline` (`UnderlineStyle { thickness, color, wavy }`), `strikethrough` (`StrikethroughStyle`).
  - Use `.with_font_family_overrides(...)` for inline monospace `code` / `pre` spans respecting `LuxurySettings::monoFont`.
  - **Shaping & Bidi:** `gpui_ce_parley` (`ParleyTextSystem`) handles mixed Cyrillic/Latin/Arabic/Hebrew RTL/LTR bidi and color emoji fallback (`Noto Color Emoji` / system emoji font).
  - **Line-break caveat (Observed in `feed.rs:1621–1638`):** GPUI-CE 0.3.0 wraps text at container width, **but does not start a new line at `\n` inside a single `div().child(text)` element**. Multi-line composers and multi-paragraph message blocks must lay out paragraphs/lines as separate child lines inside a `flex().flex_col()` container (or implement explicit multi-line `TextLayout` wrapping).
- **Color Conversions (`gpui-ce 0.3.0/src/color.rs` & `theme.rs`):**
  - `gpui::rgb(0xRRGGBB)` ignores the top byte (`alpha = 1.0`).
  - `gpui::rgba(0xRRGGBBAA)` expects **RGBA** (`0xRRGGBBAA`), whereas Telegram `.style` / Qt / `.tdesktop-theme` `#AARRGGBB` packs **ARGB** (`0xAARRGGBB`). When importing `.tdesktop-theme` / Qt colors, always preserve the swizzle from `theme.rs:124–126`:
    ```rust
    let rrggbbaa = ((argb & 0x00ff_ffff) << 8) | (argb >> 24);
    gpui::rgba(rrggbbaa)
    ```
  - `gpui::hsla(h, s, l, a)` takes **0.0..=1.0** for all four floats (**`h` is a fraction of one turn**, e.g. `43.0 / 360.0` for gold, NOT degrees!). If working in perceptual degrees, use `gpui::oklcha(lightness, chroma, hue_degrees, alpha)`.
  - `gpui::rgb_to_hsla(rgba)` converts `Rgba -> Hsla` while preserving alpha; `ColorExt::opacity(factor)` multiplies existing alpha cleanly for glass and hover tints.

### 1.5 Focus, Actions, Keyboard Events, & IME Text Input (`FocusHandle`, `KeyDownEvent`, `EntityInputHandler`)

- **Focus & Keybindings (Observed in `dialogs.rs` & `feed.rs`):**
  - Allocate handles once on entity construction: `focus: cx.focus_handle()`.
  - Attach via `.track_focus(&self.focus)`, set `.key_context("LuxuryGramFeed")`, and register global/scoped shortcuts once via `cx.bind_keys([KeyBinding::new("ctrl-k", OpenCommandPalette, None), ...])`.
  - Dispatch actions via `.on_action(cx.listener(|this, _: &ActionType, window, cx| ...))`.
  - Programmatic focus moves use `window.focus(&self.focus, cx)`.
  - `on_key_down` receives `&KeyDownEvent`: inspect `event.keystroke.key.as_str()` (`"enter"`, `"backspace"`, `"escape"`, `"up"`, `"down"`) and `event.keystroke.modifiers` (`control`, `shift`, `alt`, `platform`). Call `cx.stop_propagation()` when consuming keys like `Enter`, `Backspace`, `Escape`, or `Ctrl+V` so they do not bubble to parent handlers or trigger duplicate input.
- **Platform Text Input & IME (`EntityInputHandler`, observed in `dialogs.rs` & `feed.rs`):**
  - **Never read typed characters from `KeyDownEvent::keystroke.key_char` when an `EntityInputHandler` is installed**, or characters will double-insert and IME/dead keys will break.
  - Implement `EntityInputHandler` on the input entity using **UTF-16 offsets** (Windows Win32 IME & TSF count UTF-16 code units):
    - `text_for_range`, `selected_text_range`, `marked_text_range`, `unmark_text`, `replace_text_in_range`, `replace_and_mark_text_in_range`, `bounds_for_range`, `character_index_for_point`.
    - **Upgrade over `luxurygram-rust` prototype:** While `feed.rs` returned `None` from `bounds_for_range` and clamped the cursor to the end, the production `./rust-app` `TextInput` component should compute real cursor/selection bounds using `TextSystem` / `TextLayout` so Windows IME candidate popups track the caret accurately, and support full cursor navigation (`Left`/`Right`/`Home`/`End`/`Ctrl+Arrow`), text selection (`Shift+Arrow`, mouse drag), and `Ctrl+C`/`Ctrl+X`/`Ctrl+V`/`Ctrl+Z`/`Ctrl+Y`.
  - Install the handler on **every paint frame** while the field exists:
    ```rust
    canvas(
        move |_, _, _| (),
        move |bounds, _, window, cx| {
            window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx);
        },
    )
    .absolute()
    .size_full()
    ```
  - **Test coverage note (`feed.rs:2236–2241`):** Installing the handler takes effect after the paint pass, so `TestApp` focus-dispatch tests must draw twice before calling `window.simulate_keystrokes(...)`.

### 1.6 Custom Titlebar, Windows Platform Chrome, & Cutover Advantage

- **Window Setup (`WindowOptions` & `TitlebarOptions`, verified in `gpui-ce 0.3.0/src/platform.rs`):**
  ```rust
  WindowOptions {
      window_bounds: Some(WindowBounds::Windowed(bounds)),
      titlebar: Some(TitlebarOptions {
          title: Some("LuxuryGram".into()),
          appears_transparent: true,
          traffic_light_position: Some(point(px(14.0), px(12.0))), // macOS only
      }),
      windows_window_background: WindowsWindowBackground::MicaAltBackdrop, // or Opaque / Blurred
      window_min_size: Some(size(px(380.0), px(480.0))), // windowMinWidth / windowMinHeight
      is_movable: true,
      is_resizable: true,
      is_minimizable: true,
      ..Default::default()
  }
  ```
- **Win32 Non-Client Chrome (`gpui_ce_windows 0.3.0/src/events.rs` & `window.rs`):**
  - When `appears_transparent: true`, `gpui_ce_windows` hides the system caption bar, calculates DPI-scaled resize edges in `WM_NCHITTEST`, and translates GPUI element hitboxes marked with `.window_control_area(WindowControlArea::...)` into Win32 hit-test codes:
    - `WindowControlArea::Drag` -> `HTCAPTION` (native drag & double-click maximize)
    - `WindowControlArea::Min` -> `HTMINBUTTON`
    - `WindowControlArea::Max` -> `HTMAXBUTTON` (**enables native Windows 11 Snap Layouts flyout on hover**)
    - `WindowControlArea::Close` -> `HTCLOSE`
  - Imperative controls are also available via `window.minimize_window()`, `window.zoom_window()`, `window.toggle_fullscreen()`, `window.start_window_move()`, and `window.window_controls()`.
  - `WindowsWindowBackground` supports `Opaque`, `Transparent`, `Blurred` (`set_window_composition_attribute`), `MicaBackdrop` (`DWMSBT_MAINWINDOW`), and `MicaAltBackdrop` (`DWMSBT_TABBEDWINDOW`).
- **Architectural Relief vs. `luxurygram-rust` (`GPUI-CUTOVER.md`):**
  - `luxurygram-rust` could not embed a child HWND inside Qt because `gpui-ce 0.3.0` creates only top-level HWNDs (`Normal`, `PopUp`, `AnchoredPopup`, `Floating`, `Dialog`) with no `WS_CHILD` or `set_bounds`, forcing `SetWindowPos` overlay synchronization.
  - Because `./rust-app` owns the entire `gpui_platform::application()` event loop from startup, **all panels live in one hardware-accelerated GPUI window** with native flexbox layout, zero HWND synchronization jitter, and zero Qt dependencies.

### 1.7 Image, SVG, Surface Effects, & Animations

- **Images (`img()`, verified in `gpui-ce 0.3.0/src/elements/img.rs`):**
  - `img(source)` accepts `ImageSource`: `Resource` (URI, `PathBuf`, or embedded asset registry name), `Arc<RenderImage>` (already-decoded RGBA/BGRA pixels — ideal for Telegram media cache & `LuxuryAssets` icons), `Arc<Image>` (encoded bytes decoded off-thread), or `ImageSource::Custom(Arc<dyn Fn(...) -> Option<Result<Arc<RenderImage>, ImageCacheError>>>)` for async progressive chat media thumbnails.
  - Decodes `avif`, `jpg`, `jpeg`, `png`, `gif`, `webp`, `tif`, `ico`, `svg`, etc.
  - Use `.with_loading(|| skeleton_placeholder)` (shown automatically after `LOADING_DELAY = 200ms` so cached avatars/media never flicker) and scope memory using `image_cache(retain_all_image_cache)` for chat feeds / media galleries so old pages evict cleanly.
- **SVGs (`svg()`, verified in `gpui-ce 0.3.0/src/elements/svg.rs`):**
  - `svg().data(include_bytes!(...))` or `svg().path(...)` renders monochrome alpha-masked icons tinted with `.text_color(theme.icon_fg)` and rasterized once per size by content hash. Use `img(...)` instead of `svg()` whenever preserving multi-color vector artwork (e.g., `Telegram/Resources/art/luxury/*/app.svg` app icons or colored badges).
- **Glass & Squircle Polish (`gpui-ce 0.3.0/src/styled.rs`):**
  - **Frosted Glass:** `.backdrop_blur(px(16.0)).bg(surface.opacity(0.78))` for floating pinned bars, date capsules, selection bars, and `Ctrl+K` command palettes.
  - **Squircles:** `.rounded(px(r)).rounded_smoothing(0.6)` (or `.rounded_smoothing_ios()`) for LuxuryGram's signature `avatarCorners` squircle avatars, message bubbles, and control cards.
  - **Animations (`AnimationExt`, `Transition<T>`):** `.with_animation(...)`, `.with_spring(...)`, and `window.use_keyed_transition(key, cx, motion, init)`. **Critical caveat:** GPUI-CE does not automatically read Windows' "Show animations" OS setting (`src/elements/animation.rs:105–108`), so `./rust-app` must call `cx.set_reduce_motion(true)` when either the OS setting or LuxuryGram's `interfaceAnimations` toggle is disabled.

---

## 2. AAA UI/UX Specification for LuxuryGram GPUI

### 2.1 Visual Identity & Design System Tokens (`ThemePalette` + `ThemeMetrics`)

All styling reads exclusively from reactive `ThemeState` (`ThemePalette` + `ThemeMetrics` + `ThemeFonts`), eliminating hardcoded hex values or raw pixel numbers in views.

#### 2.1.1 Curated Built-in Themes

Each built-in theme implements the full semantic `ThemePalette` contract (mapping cleanly to and extending the 41 `theme::Color` slots in `luxurygram-rust/theme.rs` and `Telegram/lib_ui/ui/colors.palette`):

| Token Group | **Obsidian Gold** *(Luxury Midnight — Signature Default)* | **Classic Dark** *(from `night.tdesktop-theme`)* | **Tinted Blue** *(Twilight + Emerald Night variant)* | **Daylight** *(from `day-custom-base` / `day-blue`)* |
| --- | --- | --- | --- | --- |
| **Window / Chrome** (`window_bg`, `title_bg`, `rail_bg`) | `#0B0D12` / `#10131A` / `#080A0E` | `#17212B` / `#242F3D` / `#293A4C` | `#0F172A` / `#162033` / `#0B1220` *(Emerald: `#282E33`/`#3A4047`)* | `#FFFFFF` / `#F1F1F1` / `#EAECEF` |
| **Elevated & Glass** (`surface_elevated`, `surface_glass`, `border_hairline`) | `#161A23` / `#161A23C8` / `#D4AF372E` | `#1F2936` / `#1F2936D9` / `#FFFFFF14` | `#1E293B` / `#1E293BD4` / `#38BDF824` | `#FFFFFF` / `#FFFFFFD9` / `#00000014` |
| **Primary & Accent** (`accent`, `accent_hover`, `active_text`) | `#D4AF37` (Obsidian Gold) / `#E5C158` / `#F0CF6E` | `#5288C1` / `#3476AB` / `#6AB3F3` | `#38BDF8` / `#0EA5E9` / `#7DD3FC` *(Emerald: `#3FC1B0`/`#4BE1C3`)* | `#40A7E3` / `#39A5DB` / `#168ACD` |
| **Text Hierarchy** (`fg_primary`, `fg_bold`, `fg_muted`, `fg_on_accent`) | `#F3F0E6` / `#FFFFFF` / `#8E95A5` / `#0B0D12` | `#F5F5F5` / `#E9E8E8` / `#708499` / `#FFFFFF` | `#F1F5F9` / `#FFFFFF` / `#94A3B8` / `#0B1220` | `#000000` / `#222222` / `#999999` / `#FFFFFF` |
| **Dialog List** (`dialogs_bg`, `dialogs_hover`, `dialogs_active`, `unread_bg`) | `#0E1118` / `#181C26` / `#D4AF3722` / `#D4AF37` | `#17212B` / `#202B36` / `#2B5278` / `#4082BC` | `#111827` / `#1B2538` / `#1D4ED83D` / `#38BDF8` | `#FFFFFF` / `#F1F1F1` / `#419FD9` / `#40A7E3` |
| **Message Bubbles** (`msg_in_bg`, `msg_out_bg`, `msg_in_sel`, `msg_out_sel`) | `#151922` / `#221D14` / `#D4AF3738` / `#D4AF3747` | `#182533` / `#2B5278` / `#2E70A5` / `#2E70A5` | `#192338` / `#1E3A5F` / `#2563EB55` / `#2563EB66` | `#FFFFFF` / `#EFFDDE` *(Day Blue: `#DEF1FD`)* / `#C2DCF2` / `#CBEBB5` |
| **Semantic Accents** (`success`, `danger`, `warning`, `ghost_tint`, `deleted_tint`) | `#4ADE80` / `#F87171` / `#FBBF24` / `#A78BFA` / `#FB7185` | `#5DC452` / `#EC3942` / `#EBA52D` / `#8544D6` / `#EC3942` | `#34D399` / `#FB7185` / `#FBBF24` / `#818CF8` / `#F43F5E` | `#57B84C` / `#D14E4E` / `#ED9F20` / `#8544D6` / `#D14E4E` |
| **Win11 Backdrop** (`WindowsWindowBackground`) | `MicaAltBackdrop` (or `Opaque` when disabled) | `Opaque` (or `MicaAltBackdrop` opt-in) | `MicaBackdrop` / `Opaque` | `Opaque` / `MicaAltBackdrop` |

- **8-Color Peer Identity Palette:** Preserves `historyPeer1NameFg`..`historyPeer8NameFg` and two-stop userpic gradients (`historyPeer*UserpicBg` -> `historyPeer*UserpicBg2` from `colors.palette:293–329`) tuned for WCAG AA contrast on dark and light surfaces.
- **Adaptive Cover Color Engine:** Safe-Rust port of `Luxury::Ui::Palette` (`median-cut` quantizer from `luxury/ui/utils/palette.cpp`) extracting `Vibrant`, `DarkVibrant`, `Muted`, and `DarkMuted` swatches from album art (audio player & expanded player) and profile covers when `adaptiveCoverColor` is enabled.
- **`.tdesktop-theme` Import & Live Override:** Safe parser for `colors.tdesktop-theme` key-value files + `background.{jpg,png}` / `tiled.*` inside zip themes, updating `ThemeState` in one atomic `cx.set_global(...)` frame.

#### 2.1.2 Typography Hierarchy & Spacing/Geometry Metrics

| Role | Size / Line Height | Weight (`FontWeight`) | Notes |
| --- | --- | --- | --- |
| **Display / Modal Title** | `20px` / `28px` | `BOLD` (700) | Onboarding, Control Center section banners |
| **Section / Topbar Title** | `15px` / `20px` | `SEMIBOLD` (600) | Chat header peer title, inspector header |
| **Dialog Name** | `14px` / `19px` | `SEMIBOLD` (600) | Matches `semiboldFont` in `dialogs.style` |
| **Message Body** | `14px` / `20px` *(user-scalable)* | `NORMAL` (400) | Inherits root font (`Segoe UI` / `Inter`), supports mixed RTL/LTR |
| **Dialog Subtitle / UI Label** | `13px` / `18px` | `NORMAL` (400) | Matches `dialogsTextFont` / `boxFontSize` |
| **Timestamp / Metadata / Service** | `11.5px–12px` / `16px` | `MEDIUM` (500) / `SEMIBOLD` | Tabular numerals for timestamps & counters |
| **Unread Badge / Micro Chip** | `11px–12px` / `14px` | `BOLD` (700) | Matches `dialogsUnreadFont` (`12px bold`), `luxuryFunStatChipFont` (`11px`) |
| **Monospace / Code / Peer ID** | `13px` / `19px` | `NORMAL` (400) | Respects `LuxurySettings::monoFont` (default `Cascadia Mono` / `JetBrains Mono`) |

**Core Layout & Component Metrics (from `design-tokens` + `.style` files):**
- Minimum window: `380 × 480 px` (`windowMinWidth` / `windowMinHeight`); default launch `1180 × 760 px`.
- Custom titlebar height: `38 px`.
- Left folder rail width: `72 px` (`windowFiltersWidth`).
- Chat list column: `260 px` min – `540 px` max (`columnMinimalWidthLeft`..`columnMaximalWidthLeft`), default `340 px`, row height `62 px` (`dialogsRowHeight`), avatar `46 px` (`AVATAR_SIZE`), unread pill `19 px` height.
- Chat feed: bubble max width `430 px * wideMultiplier` (`msgMaxWidth` = `430 px`, expanding cleanly on wide screens up to `660 px`), default bubble radius `16 px` (`messageBubbleRadius`), squircle corner smoothing `0.6`, service time badge padding `7 × 2 px` (`LUXURY_SERVICE_TIME_BADGE_*`), avatar corners `avatarCorners` (`0` = square .. `max` = circle).
- Right inspector drawer: `292 px` min – `392 px` max (`columnMinimalWidthThird`..`columnMaximalWidthThird`), default `340 px`, collapsible on toggle or narrow viewports (`< 960 px` switches to slide-over overlay).

#### 2.1.3 Motion, Hover, & Selection Polish

- **Micro-interactions:** `120–160 ms` cubic-bezier transitions for hover backgrounds (`dialogs_hover`, icon buttons), `200 ms` spring for drawer expand/collapse and floating FAB appear/hide, `1600 ms` subtle pulse halo (`LUXURY_WATCHER_PULSE_DIAMETER = 16px`) for live watcher/active recording states.
- **Hover-reveal message actions:** Floating quick-action pill (`Reply`, `React`, `Translate`, `Edit History`, `More`) fades in on bubble hover (`0 -> 1` opacity over `90 ms`) without shifting message layout.
- **Reduced motion:** Honors both OS reduced-motion preference and `interfaceAnimations = false` by clamping animation durations to `0 ms`.

---

### 2.2 Layout Architecture & Workspace Surfaces

```text
+---------------------------------------------------------------------------------------------------+
| [LG Icon] LuxuryGram   [● Connected · WS 18ms] [👻 Ghost] [🎥 Streamer]   [🔍 Ctrl+K Palette]  [- □ ×] | <- 38px Custom Titlebar
+------+---------------------------+-------------------------------------------+--------------------+
| [Ac] | [ Search chats...  Ctrl+F]| [Avatar] Design Team        [Search][👁][ℹ]| Inspector   [×]    | <- 56px Stage Header
| ---- |---------------------------|-------------------------------------------|--------------------|
| [All]| [●] Alice            14:22|  [📌 Pinned: Release checklist v1.0.26]    | [Profile][Media][⏳]|
| [12] |     See you at ten     [3]|-------------------------------------------|--------------------|
|      |---------------------------|               [ Today ]                   |  [Large Avatar]    |
| [Pri]| [ ] Bob              13:05|  [Av] Alice                               |  ID: -1001928374   |
|  [4] |     Draft: check...       |  | > Reply: "Build green"                 |  +1 234 567 8900   |
|      |---------------------------|  | Updated the GPUI spec! [🧹][edited] 14:20|--------------------|
| [Grp]| [ ] Rust Core        12:41|  | [👍 4] [🔥 2]                           |  Shared Media Grid |
|      |     cargo clippy ok   [✓✓]|                                           |  [img][img][img]   |
| [Chn]|                           |                      Outgoing msg  [✓✓]   |  [img][img][img]   |
|      |                           |                                           |--------------------|
| [⚙]  |                           |           [ ↓ 4 ] (Scroll-to-Bottom FAB)  |  Anti-Recall Log   |
| [👻] |                           |-------------------------------------------|  14:21 Edited:     |
|      |                           | [↩ Replying to Alice] [👻 Ghost]      [×] |   - "old text"     |
|      |                           | [📎][⌘][B][I][</>][😀] Write a message [➤]|   + "new text"     |
+------+---------------------------+-------------------------------------------+--------------------+
  72px      260–540px (Resizable)               Fluid Stage (>=380px)             292–392px Drawer
```

#### 2.2.1 Custom Frameless Titlebar, Status Pills, & Global `Ctrl+K` Command Palette

- **Titlebar (`38 px` height):**
  - Left: Active LuxuryGram app emblem (`Telegram/Resources/art/luxury/<appIcon>/app.{png,svg}`), window title/active account label, and **Connection & Privacy Pill Strip**:
    - **MTProto / WebSocket Pill:** Shows transport state (`Connected · WS` / `TCP` / `Connecting...` / `Proxy`), DC id, and live RTT (`ms`); clicking opens quick proxy/transport popover.
    - **Ghost Mode Pill:** Illuminates in purple/gold when active, summarizing active suppressions (e.g., `No Read · No Online`), single-click toggles Ghost Mode or Shift-click opens granular Ghost popover.
    - **Streamer Mode Badge:** Highlighted red/amber lock badge when active (`streamerMode`), masking sensitive titles/notifications/previews.
  - Center/Right: **Global Command Palette Button** (`Search or Jump…  Ctrl+K`) inside a `WindowControlArea::Drag` spacer, followed by native Windows caption buttons (`WindowControlArea::Min`, `WindowControlArea::Max`, `WindowControlArea::Close`) styled to match `titleButton*` palette semantics (crimson `#E81123` hover on Close).
- **Global `Ctrl+K` Command Palette (`ModalOverlay`):**
  - Glass backdrop (`backdrop_blur(px(20.0))`), centered `580 px` floating modal with fuzzy search input (`EntityInputHandler`) and virtualized `uniform_list` results:
    - Jump to any chat, folder, or saved messages;
    - Execute instant commands (`Toggle Ghost Mode`, `Toggle Streamer Mode`, `Mark All Read`, `Switch Theme: Obsidian Gold / Classic Dark / Daylight`, `Open Control Center`, `Inspect Performance HUD`, `Switch Account`).

#### 2.2.2 Slim Left Folder Rail (`72 px`)

- **Account Switcher (Top):** Shows current account's `LuxuryUserpic` with active accent ring + quick multi-account stack/popover (hover/click shows all accounts with unread badges & per-account Ghost Mode status, matching `settings_luxury.cpp` `AccountAction` + `GlobalAction`).
- **Folder Tabs (`uniform_list` or vertical scroll stack):**
  - Renders `All Chats` (hidden if `hideAllChatsFolder`) + Telegram folders + custom folder icons (`Contacts`, `Groups`, `Channels`, `Bots`, `Unread`, etc.).
  - Unread counter pills respect `hideNotificationCounters` and muted/unmuted distinction (`sideBarBadgeBg` vs `sideBarBadgeBgMuted`).
- **Bottom Utility Anchors:** Quick toggles for Ghost Mode (`luxuryGhostIcon`), Streamer Mode (`luxuryStreamerModeMenuIcon`), Night/Theme cycle, and Settings / LuxuryGram Control Center gear (`menuIconCustomize`).

#### 2.2.3 Resizable Virtualized Chat List Column (`260–540 px`)

- **Top Search & Filter Bar:**
  - `Ctrl+F` focuses the search box (`EntityInputHandler`), supporting instant local substring/fuzzy filtering + global Telegram search results + filter chips (`Unread`, `Deleted Saved`, `Watched`).
- **Virtualized Chat Rows (`uniform_list`, `62 px` standard / `72–96 px` for tagged/forum rows):**
  - Avatar (`46 px`) rendered via `img()` with `LuxuryUserpic` dynamic corner radius (`avatarCorners`) + online status dot (`dialogsOnlineBadgeFg` / `dialogsOnlineBadgeFgActive`).
  - Line 1: Chat type glyph (channel/group/bot/secret), bold title, verified/scam/watched/premium badges (`hidePremiumStatuses` respected), timestamp (`dialogsDateFont`).
  - Line 2: Draft prefix (`dialogsDraftFg`), outgoing sender prefix (`You:`) or group sender (`dialogsTextFgService`), truncated subtitle, outgoing check/double-check (`dialogsSentIconFg`), pin/mute icons, and `19 px` unread pill (`12 px bold`).
  - Right-click context menu: Pin, Mute, Mark Read (local/server), **Watch Chat**, **Per-Dialog Filters**, Archive, Delete.
- **Drag-to-Resize Divider:** `4 px` hit-target vertical splitter (`cursor_col_resize`) updating column width clamped to `[260px, 540px]` and persisting to settings.

#### 2.2.4 Fluid Chat Stage (`>= 380 px`)

- **Chat Header (`56 px`):** Peer avatar, title, live status (`online`, `last seen` respecting `showLastSeenSeconds`, `typing...`), optional inline **Peer ID Pill** (`showPeerId`: Hidden / Telegram API / Bot API), **Watched indicator**, quick admin buttons (`topBarAdmins`, `topBarRecentActions` when `quickAdminShortcuts`), search-in-chat, plugins button (`topBarPlugins`), and right inspector drawer toggle.
- **Floating Pinned Bar (`44 px`):** Frosted glass strip pinned over the top of the feed (`backdrop_blur`), showing pinned message snippet, thumbnail, cycle index (`1/3`), and unpin/close action.
- **Virtualized Feed (`list()` with `ListAlignment::Bottom`, `FollowMode::Tail`):**
  - **Date Capsules:** Floating centered pill (`rounded_full`, translucent glass) separating calendar days.
  - **Rich Message Bubbles (`max_w(430px * wideMultiplier)`):**
    - Optional `33 px` (`msgPhotoSize`) avatar at group bottom/top for incoming group messages; consecutive messages within `900 s` (`ATTACH_SECONDS`) suppress redundant sender headers.
    - **Reply / Quote Strip:** Colored `2 px` vertical bar (`msgReplyBarSize`), optional `32 px` preview thumbnail (`historyReplyPreview`), sender name + snippet, supporting `simpleQuotesAndReplies`.
    - **Forward Header:** Origin peer / channel / hidden-sender attribution.
    - **Media & Attachments:** Responsive album mosaic grid, photo/video with inline progress ring & `msgDateImgBg` time pill, round video messages, interactive audio waveform scrubber, document card with extension badge, rounded stickers (`STICKER_ROUNDING_SIZE = 5px`), webpage rich preview.
    - **Entity-Styled Text (`StyledText`):** Bold, italic, underline, strikethrough, inline monospace (`monoFont`), fenced code block header with language label + one-click Copy, interactive spoilers (click to reveal), clickable URLs/mentions/hashtags (respecting `disableOpenLinkWarning`).
    - **Anti-Recall, Edit History, & Luxury Badges:**
      - **Deleted Message State:** Rendered in-place with `semiTransparentDeletedMessages` (`opacity(0.62)`), subtle dashed border (`border_dashed()`), and `deletedMark` badge (`🧹` or custom string from `LuxurySettings::deletedMark`, or icon when `replaceBottomInfoWithIcons`).
      - **Edited Message State:** Shows `editedMark` + timestamp (`showMessageSeconds`); clicking opens the **Message Edit-History Timeline** in the right inspector drawer showing every captured revision (`EditedMessage`).
      - **Channel Post Author / Views Pill:** Matches `LUXURY_SERVICE_TIME_BADGE_*` padding (`7×2 px`).
      - **Inline Translation Block:** Expands seamlessly under bubble text with provider attribution (`Telegram`, `Google`, `Yandex`, `Native`).
    - **Reaction Pills:** Grouped emoji/custom-emoji reaction chips with count and active-selected highlight (`showChannelReactions` / `showGroupReactions` / `showPrivateChatReactions`).
    - **Multi-Select Action Bar:** Floating glass bar (`luxuryTopBarSelect*`) with `Forward`, `Forward (No Author)`, `Forward (No Caption)`, `Message Shot`, `Select Between`, `Send Now` (for scheduled), and `Delete`.
- **Floating Scroll-to-Bottom FAB:** Appears smoothly when `!list_state.is_following_tail()`, showing unread count pill; clicking calls `scroll_to_end()` + `set_follow_mode(FollowMode::Tail)`.

#### 2.2.5 Intelligent Composer

- **Context Banner:** Shows `Reply to <Peer>`, `Editing message`, or `Forwarding N messages` (with `Hide Author` / `Hide Caption` toggles) + `Esc` cancel button.
- **Attachment Staging Strip:** Horizontal scrollable strip of queued photos/videos/files with thumbnail preview, `Send as File` / `Compress` / `Spoiler` toggles, and drag-reorder/remove.
- **Formatting & Utility Toolbar (Configurable via `show*InMessageField` settings):**
  - Rich text chips (`Bold`, `Italic`, `Mono`, `Strikethrough`, `Spoiler`, `Quote`, `Link`), **Attach (`📎`)**, **Bot Commands (`⌘`)**, **Auto-Delete TTL (`⏱`)**, **AI/Plugin Refiner (`✨`)**, and **Emoji/Sticker/GIF Drawer toggle (`😀`)**.
- **Multi-line Text Input (`EntityInputHandler`, `max_h(px(224.0))`):**
  - Full caret movement, selection highlighting, clipboard text + image/file paste, `Shift+Enter` newline, `Enter` submit (with `4 KiB`+ chunking/long-message handling), IME `marked_text_range` underline and accurate `bounds_for_range` candidate window positioning.
- **Emoji / Sticker / GIF Drawer:** Floating or docked `360 × 420 px` panel with category rail, search input, `uniform_list` virtualized grid, and recent/faved unlimited tabs (`unlimitedRecentStickers`, `unlimitedFavedStickers`).
- **Send Zone & Ghost Indicator:**
  - Displays a subtle **Ghost Indicator Pill** (`Silent` / `Scheduled` / `No Read`) whenever `shouldSendWithoutSound()` or `isUseScheduledMessages()` is active.
  - Primary Send button (with right-click/long-press menu: `Send without sound`, `Schedule message`) or Voice/Video-Note record button when empty.

#### 2.2.6 Collapsible Right Inspector Drawer (`292–392 px`)

Switchable via three pill tabs at the top of the drawer:
1. **Profile & Controls:** Avatar, title, verification/scam/bot badges, bio, copyable username & **Peer ID (`TelegramApi`/`BotApi`)**, registration date (`infoProfileLabeledButtonRegistrationDate`), notification toggle, **Watch Chat (Media & Presence)** toggle, **Per-Dialog Regex Filters** shortcut, **FunStat Summary Card**, and common groups/members list.
2. **Shared Media:** Filter pills (`Media`, `Files`, `Links`, `Music`, `Voice`, `GIFs`) over a `uniform_list` grid with lazy thumbnail decoding (`image_cache`) and instant click-to-jump or lightbox viewer.
3. **Anti-Recall & Edit History Timeline:** Uses `LUXURY_WATCHER_*` design metrics (`LUXURY_WATCHER_CARD_RADIUS = 12px`, `LUXURY_WATCHER_DETAIL_RADIUS = 6px`):
   - **Message Revisions:** Chronological stack of `EditedMessage` snapshots with inline word/line diff highlights (removed text tinted `danger`, added text tinted `success`) and exact edit timestamps.
   - **Deleted Feed:** All captured `DeletedMessage` items for this chat with search box and jump-to-context anchor.
   - **Presence & Events (`OnlineEvent`, `WatchEvent`):** Online/offline session durations and profile/gift/reaction changes with animated pulse dot (`LUXURY_WATCHER_DOT_SIZE = 10px`).

#### 2.2.7 Modal & Full Workspace Views

1. **Authentication Onboarding (QR + Phone + 2FA):**
   - Centered glass onboarding card (`460 px` wide) over Obsidian Gold / Mica canvas with LuxuryGram logo (`LUXURY_STARTUP_LOGO_SIZE = 72px`).
   - **Tab 1 — Instant QR Login:** Live-rendered QR SVG/image with step-by-step instructions and auto-refresh token timer.
   - **Tab 2 — Phone + OTP + 2FA:** Country picker, formatted phone field, OTP digit boxes with resend timer, and 2FA password step (plus local passcode setup integrating `zxcvbn-translit` dictionary strength feedback).
2. **LuxuryGram Control Center (Unified Settings Workspace):**
   - Two-column master-detail modal/view (`240 px` category sidebar + `ScrollHandle` detail pane + live setting search), covering all `LuxuryMain` & Telegram settings:
     - **Ghost Mode:** Global vs. per-account selector, 5 server/packet toggles (`Read Messages`, `Read Stories`, `Online`, `Upload Progress`, `Offline After Online`) with privacy-revision lock badges, `Mark Read After Action`, `Send via Scheduled`, `Send Without Sound`, `Suggest Ghost Before Story`.
     - **Anti-Recall & Watcher:** `Save Deleted Messages` (incl. when locked), `Save Edit History`, `Save for Bots`, `Semi-Transparent Deleted`, custom `Deleted`/`Edited` marks, `Track Online History`, Watched Chats list, `Watcher` global viewer (`520 × 480 px`, `LUXURY_WATCHER_WIDTH`/`HEIGHT`).
     - **Filters & Moderation:** Global & per-chat regex filter editor (`reversed`, `caseInsensitive`, `exclusions`), Shadow-Ban list, `Hide from Blocked`, `Filter Zalgo`.
     - **Streamer Mode & Security:** Streamer Mode toggle & OS window-capture detection status, notification/tray/drawer redaction toggles, Local Passcode & Windows Hello.
     - **Network & Proxy:** `WebSocketTransport` (`Off`/`Auto`/`Always`), MTProto/SOCKS5/HTTP proxy list with live latency probe, `webAppProxyBypass`.
     - **Appearance & Branding:** Curated theme cards + `.tdesktop-theme` importer, **App Icon Picker** (`ICON_PICKER_ICON_SIZE = 64px` grid over all 12 bundled variants in `Telegram/Resources/art/luxury/*`), `Avatar Corners` live preview + slider + `Single Corner Radius`, `Menu Radius` preview + slider, `Message Bubble Radius` slider, `Remove Message Tail`, `Wide Multiplier`, `Mono Font` selector, Drawer/Tray/Composer button customization.
     - **Plugins & FunStat:** Plugin installer/consent/permission toggles, FunStat key & base URL config.
     - **Downloads, Storage & Hotkeys:** Active downloads queue, content-addressed SHA-256 media cache usage & cap slider, LSM/Redb database metrics & compaction button, interactive hotkey binder (`Ctrl+K`, Ghost toggle, Streamer toggle, Search).
     - **Live Performance Telemetry (`Ctrl+Shift+P` HUD + Control Center Tab):** Real-time GPUI frame budget (`µs`/`ms` + 120 Hz frame graph), virtualized rendered vs. total rows (`feed` & `dialogs`), Tokio/MTProto packet rate, Rayon worker queue depth, DB p50/p99 read & search latency, and `mimalloc` RSS footprint.

---

### 2.3 Reusable Crates & Upgrade Plan from `luxurygram-rust`

The two pure/shared library crates in `luxurygram-rust` should be ported cleanly into `./rust-app/crates/` under **Rust Edition 2024**, `unsafe_code = "forbid"`, and `clippy::pedantic` (`-D warnings`):

| Source in `luxurygram-rust` | Target in `./rust-app` | Required Cleanup & Upgrades |
| --- | --- | --- |
| `rust/crates/zxcvbn-translit/` | `./rust-app/crates/zxcvbn-translit/` (or module in `crates/core`) | 1. **Keep pure-Rust core** (`decode_utf8`, `lowercase_cyrillic`, `transliterate_cyrillic`, `map_word`, `transform_optimized`) which has proven 7/7 black-box parity and 1.78×–2.52× speedup.<br>2. **Remove the `ffi` module (`unsafe` C ABI)** and `cdylib` target so the entire workspace strictly satisfies `#![forbid(unsafe_code)]`.<br>3. **Upgrade for `clippy::pedantic` + Edition 2024:** Replace `as` casts (`u32::from`, `usize::try_from`), add `#[non_exhaustive]` on `TransformError`, add `# Errors` doc sections, derive `Debug` on all public types, remove `main.rs` CLI if only library use is needed (or keep behind an optional bin/example).<br>4. Retain all 7 deterministic unit/oracle tests (`Ёлка`, `Ґа`, `chffffff`, CRLF/tabs, invalid UTF-8). |
| `rust/crates/design-tokens/` + `rust/tools/generate-tokens.ps1` | `./rust-app/crates/design-tokens/` + Rust generator in `xtask` | 1. **Keep all 51 fork scalar tokens** (`ICON_PICKER_*`, `LUXURY_WATCHER_*`, `LUXURY_PLAYER_*`, `LUXURY_STARTUP_*`, `LUXURY_SERVICE_TIME_BADGE_*`, `STICKER_ROUNDING_SIZE`, `LUXURY_TOOLTIP_DELAY`, `MESSAGE_SHOT_PADDING`, `UNREAD_PILL_PADDING`).<br>2. **Close the documented composite gap (`ADR-009` / `MAPPING.md`):** Extend the generator to emit:<br>   - Core layout scalars from `dialogs.style`, `chat.style`, `window.style` (`DIALOGS_ROW_HEIGHT = 62.0`, `DIALOGS_PHOTO_SIZE = 46.0`, `MSG_MAX_WIDTH = 430.0`, `WINDOW_FILTERS_WIDTH = 72.0`, `COLUMN_MINIMAL_WIDTH_LEFT = 260.0`, etc.);<br>   - Typed `Margins { top, right, bottom, left }`, `Size2D { width, height }`, and `Point2D { x, y }` `const` structs (e.g., `LUXURY_WATCHER_CARD_PADDING`, `MSG_PADDING`);<br>   - Named `const u32` `0xRRGGBBAA` color palettes extracted from `colors.palette` & `Telegram/Resources/*.tdesktop-theme`.<br>3. Add `[lints] workspace = true` (`unsafe_code = "forbid"`, `missing_docs`, `clippy::pedantic`). |
| `rust/apps/luxurygram-shell/src/message.rs` & `feed.rs` | `./rust-app/crates/domain/` + `./rust-app/crates/ui/` | Extract `MessageId { peer, message }`, `ATTACH_SECONDS = 900`, `apply_grouping`, and the scroll-anchor `rekeys` folding algorithm into `crates/domain` (with unit + `proptest` invariants); keep GPUI `ListState` / `EntityInputHandler` / `ThemeState` wiring cleanly inside `crates/ui`. |
| `rust/apps/luxurygram-shell/src/theme.rs` | `./rust-app/crates/ui/src/theme/` | Reuse the verified `0xAARRGGBB` -> `0xRRGGBBAA` (`gpui::rgba` / `rgb_to_hsla`) converter and 41-slot semantic palette structure, upgrading from global `RwLock` + C ABI array to typed `ThemePalette` structs + GPUI `Global` + `.tdesktop-theme` parser. |
