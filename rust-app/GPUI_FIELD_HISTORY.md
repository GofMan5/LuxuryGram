# GPUI-CE (`0.3.0`) Field Engineering History — LuxuryGram Reference Log

Structured engineering record distilled from building **LuxuryGram** (`100%` Safe Rust + `gpui-ce 0.3.0`, Windows x64 + Linux CI) for evolving the **`luxury-rust`** skill (`https://github.com/GofMan5/luxury-rust`) with GPUI best practices, real failure modes, and proven fixes.

---

## 1. Crate Stack & Linux System Dependencies (`Cargo.toml`, `.github/workflows/rust.yml`)

- **Core GPUI workspace deps (`Cargo.toml`):**
  - `gpui = { package = "gpui-ce", version = "=0.3.0", default-features = false, features = ["font-kit", "image-default-formats"] }`
  - `gpui_platform = { package = "gpui_ce_platform", version = "=0.3.0", default-features = false }`
  - `gpui_ce_elements = { version = "=0.3.0" }`
  - Dev-dependency for `crates/ui`: `gpui = { package = "gpui-ce", version = "=0.3.0", features = ["test-support"] }`.
- **Required Linux build packages (`ubuntu-latest` CI):**
  `pkg-config libasound2-dev libfontconfig1-dev libfreetype-dev libssl-dev libvulkan-dev libwayland-dev libx11-dev libx11-xcb-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libxkbcommon-x11-dev`.
- **Composition split (strict Elm/Hexagonal separation):**
  - `crates/ui` owns views, themes, icons, fonts, IME input, and `UiBridge` (`ArcSwap<UiSnapshot>` lock-free read + `flume::Sender<CoreCommand>` bounded dispatch). **Zero Tokio, zero blocking disk/DB/network calls in `render()`.**
  - `crates/app` owns `gpui_platform::application()`, `AssetSource`, window creation, OS startup/shutdown hooks (`cx.on_app_quit`), and optional Win32 affinity isolation.

---

## 2. Fonts, Bundled `.ttf` Faces & Cross-Script Fallbacks (`crates/ui/src/fonts.rs`)

### Pitfalls Observed & Fixed
1. **Relying on system `"Segoe UI"` breaks cross-platform typography & weights:**
   - Fix: Embed bundled `.ttf` files (`OpenSans-Regular.ttf`, `OpenSans-SemiBold.ttf`, `OpenSans-Italic.ttf`, `OpenSans-SemiBoldItalic.ttf`, `Vazirmatn-UI-NL-Regular.ttf`, `Vazirmatn-UI-NL-SemiBold.ttf`) via `include_bytes!(...)` as `Cow<'static, [u8]>` and register them with `cx.text_system().add_fonts(...)` inside both `gpui_platform::application().run(...)` (`crates/app/src/main.rs`) and the root view constructor (`LuxuryGramShell::new` in `crates/ui/src/lib.rs`).
2. **`"Segoe UI Symbol"` before `"Segoe UI Emoji"` turns color emojis monochrome:**
   - `gpui_ce_parley` (`fontique`) resolves fallback families in slice order. Putting `"Segoe UI Symbol"` before `"Segoe UI Emoji"` matches outline glyphs instead of color emoji.
   - Fix: Always order `"Vazirmatn UI NL"`, `"Segoe UI"`, **`"Segoe UI Emoji"`** *before* `"Segoe UI Historic"`, `"Sans Serif Collection"`, `"Segoe UI Symbol"`, `"Ebrima"`, `"Nirmala UI"`, `"Cambria Math"`.
3. **Requesting `FontWeight::BOLD` (`700`) when only `Regular` (`400`) + `SemiBold` (`600`) exist:**
   - `fontique::resolve_face` may trigger synthetic embolden synthesis on `700`. Use `FontWeight::SEMIBOLD` (`600`) for crisp headings, badges, and buttons (`style_core_font.cpp` `QFont::DemiBold` parity).
4. **Headless `TestApp` vs live `ParleyTextSystem`:**
   - `gpui-ce`'s headless `TestTextSystem::all_font_names()` returns `Vec::new()` in unit tests, whereas live `ParleyTextSystem` populates registered + OS families. Font registration guards (`register_bundled_fonts`) and font-discovery assertions must guard for `!all_font_names().is_empty()`.
5. **Monospace settings wiring:**
   - Store `mono_font` in domain settings & `LuxuryTheme`, and pass `luxury_mono_font(&settings.mono_font)` explicitly onto `<pre>` code cards (`timeline/bubble_entities.rs`) and ID badges rather than assuming OS defaults.

---

## 3. Monochrome PNG Masks, `ImageSource::Custom` & BGRA8 Format (`crates/ui/src/icon_tint.rs`)

### Pitfall: Opaque Black Squares on PNG Icons
- `gpui::img(path)` does **not** tint monochrome PNGs via `.text_color(...)`, and legacy C++/`tdesktop` PNG icon masks often use white glyphs baked onto opaque black corners (`has_opaque_black_corners`, alpha `= 255`, RGB `[0, 0, 0]`). Rendering those directly yields ugly black rectangles in dark/light themes.

### Proven Solution (`icon_tint.rs` + `icons.rs`)
- For `.svg` icons: `svg().path(path).size(px(sz)).text_color(color)` tints natively.
- For monochrome `.png` masks (`icons/ui/common/*.png`, `icons/ui/luxury/*.png`):
  1. Load PNG bytes through `AssetSource` (`cx.asset_source().load(path)`), decode with `image`.
  2. When corners are opaque black (`[0, 0, 0, 255]`), derive output alpha from luminance (`r.max(g).max(b)`); otherwise multiply existing alpha.
  3. **CRITICAL:** `gpui::RenderImage` consumes **`BGRA8`** byte order (`[b, g, r, out_alpha]`), **not** `RGBA8`! Swapping `R`/`B` into `BGRA8` prevents inverted red/blue colors.
  4. Cache `Arc<RenderImage>` in an `OnceLock<Mutex<HashMap<(&'static str, [u8; 4]), Arc<RenderImage>>>>` keyed by `(path, [r, g, b, a])`, and pass `ImageSource::Custom(Arc::new(...))` to `img(...)` with `.with_fallback(...)`.

---

## 4. Custom Drawing (`gpui::canvas`), Flex Overflow & Performance (`crates/ui/src/components/`)

1. **Avoid huge DOM grids & `.floor()` rounding drift (`components/tdesktop.rs`):**
   - Building a `37x37` QR code from `1,369` nested `div` elements with integer `.floor()` cell sizing caused `28px` bloated white padding (`4 * 37 = 148px` inside `204px`) and jagged edges.
   - Fix: Paint dense procedural graphics (QR modules, rounded finder patterns, charts, waveforms) inside a single **`gpui::canvas`** using `window.paint_quad(PaintQuad::new(bounds).background(color).corner_radii(radius))` with floating-point pitch `size / f32::from(count)`.
2. **Prevent horizontal blowout in nested flex rows:**
   - Text/flex children inside horizontal rows push siblings off-screen unless `.min_w_0()` and `.overflow_hidden()` are set on expanding flex containers (`flex_1().min_w_0()`).
3. **Scrollable panels inside overlays:**
   - GPUI requires an explicit element `.id(...)` + `.overflow_y_scroll()` on bounded containers (`flex_1().overflow_hidden()` wrapper or `max_h(...)`).
4. ** IME & UTF-16 <-> UTF-8 safety (`components/text_input/ime_render.rs`):**
   - Windows/OS IME APIs (`EntityInputHandler`) supply UTF-16 indices while Rust `String` indexing is UTF-8 bytes; always translate ranges via `gpui::utf16_to_utf8_offset` and `gpui::utf8_to_utf16_offset` clamped within `0..=text.len()`.

---

## 5. Window Chrome, Mica Alt, Capture Protection & Alpha Safety (`crates/ui/src/lib.rs`, `theme.rs`, `titlebar.rs`)

- **Frameless Windows 11 Mica Alt titlebar:**
  - Use `TitlebarOptions { title: Some(...), appears_transparent: true, traffic_light_position: None }` + `windows_window_background: WindowsWindowBackground::MicaAltBackdrop`.
  - Pair titlebar drag strip with `.window_control_area(WindowControlArea::Drag)` and explicit `Min` / `Max` / `Close` window control areas + click handlers (`window.minimize_window()`, `window.zoom_window()`, `window.remove_window()`).
- **Theme Backdrop Alpha Preservation (`theme.rs`):**
  - When Mica Alt is active, `window_bg` and `rail_bg` carry tuned translucent alpha (`0.90..0.96`). Accent-color overrides (`apply_accent_override`) must update *only* accent tokens (`accent`, `accent_hover`, `active_text`, `accent_subtle`, `gold_badge`) and never overwrite `window_bg`/`rail_bg` alpha.
- **`unsafe` isolation:**
  - Any Win32 FFI (`SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` via `raw_window_handle`) belongs inside its own tiny audited crate (`win-capture-guard`), keeping `crates/ui` and `crates/app` `#![forbid(unsafe_code)]`.

---

## 6. Automated Visual Verification on Windows (`PrintWindow` + `EnumWindows`)

When testing live GPUI binaries compiled as console+GUI Windows apps:
1. **`Process.MainWindowHandle` pitfall:** Launching an `.exe` directly can attach a `ConsoleWindowClass` / `PseudoConsoleWindow` handle as `MainWindowHandle`, causing screenshots and clicks to hit a black terminal window instead of the GPUI window!
   - Fix: Launch with `-RedirectStandardOutput` / `-RedirectStandardError`, enumerate visible top-level windows with `EnumWindows` matching `GetWindowThreadProcessId == pid` and rejecting `ConsoleWindowClass` / `PseudoConsoleWindow` until size > `500x400`.
2. **High-DPI coordinate mismatch:** Without `SetProcessDPIAware()`, `GetWindowRect` and `SetCursorPos` disagree on scaled Windows monitors (`125%`/`150%`). Call `SetProcessDPIAware()` + `GetClientRect` + `ClientToScreen` + `SwitchToThisWindow(hwnd, true)` + `PostMessage(WM_MOUSEMOVE / WM_LBUTTONDOWN / WM_LBUTTONUP)` and capture GPU frames via `PrintWindow(hwnd, hdc, PW_RENDERFULLCONTENT = 2)`.

---

## 7. Multi-Agent Cargo & Clippy Hygiene in Large GPUI Workspaces

- Serialize `cargo` invocations (single `cargo` holder at a time) and export `CARGO_INCREMENTAL=0` on Windows to avoid PDB locking (`LNK1104`/`C1041`) and target-dir thrashing.
- Keep `<= 500` LOC per `.rs` file (`<= 100` lines per function for `clippy::too_many_lines`), zero numeric `as` casts (`clippy::as_conversions`), zero extra bool params (`clippy::fn_params_excessive_bools`), and gate platform-only helpers with `#[cfg(any(target_os = "windows", test))]` so `--all-targets` (`bin` + `test`) passes `clippy -- -D warnings` on both Windows and Linux CI.
- Pass method references directly to GPUI animation updaters (e.g. `gpui::Styled::opacity` instead of `|el, delta| el.opacity(delta)`) to satisfy `clippy::redundant_closure_for_method_calls`.

---

## 8. Full-Pane Settings & Sheet Overlays Below Custom Titlebar (`crates/ui/src/modals/quick_settings*.rs`, `lib.rs`)

- **Mounting full-pane sheets cleanly:** Because `LuxuryGramShell::render` places `render_titlebar` above a `flex_1().overflow_hidden()` body container that hosts both `workspace_el` and `overlay_el`, any full-window view (`size_full().absolute().top(px(0.0)).left(px(0.0))`) inside `overlay_el` automatically spans edge-to-edge **while keeping native/custom Min/Max/Close caption buttons accessible**.
- **Flush symmetrical content width:** Match card max width (`max_w(px(1080.0))`) cleanly to common desktop viewports (`1180px` client minus `236px` left rail) instead of hard-capping at `760px`, so elevated `rounded(14px)` cards align flush under the top-right `✕` close control.


---

## 9. `Context::defer_in` Double-Lease Panic on `on_submit` / `on_change` (`crates/ui/src/components/text_input/mod.rs`)

- **Symptom:** Pressing `Enter` to send a message (or any input callback calling `.update(cx, ...)` / `.read(cx)` on the same `Entity<LuxuryTextInput>`) panicked inside `gpui-ce-0.3.0/src/app/entity_map.rs:176`:
  `cannot update luxurygram_ui::components::text_input::LuxuryTextInput while it is already being updated`.
- **Root cause:** `Context::defer_in(window, |view, window, cx| ...)` wraps the deferred closure in `view.update(cx, ...)` (`gpui-ce-0.3.0/src/app/context.rs:596`), so the entity lease is **still held** when the callback runs. Calling `self.composer_input.update(cx, LuxuryTextInput::clear)` inside `on_submit` therefore double-leases the entity.
- **Fix:** Use `window.defer(cx, move |window, cx| cb_ref(&current, window, cx))` (`gpui-ce-0.3.0/src/window.rs:3362`), which executes on the `App` effect queue with zero entity lease held.
- **Testing lesson:** Exercise the real `handle_key_down(&enter, win, icx)` + `window.draw()` path in `TestApp` (calling `submit_composer_text` directly bypasses `trigger_submit` and hides the crash!), and use `PostMessageW` (`CharSet.Unicode`) rather than ANSI `PostMessage` when injecting Cyrillic `WM_CHAR` messages on Windows.
