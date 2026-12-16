//! Embedded `LuxuryGram` brand icon assets and GPUI [`gpui::AssetSource`] implementation.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use anyhow::{Context as _, Result, bail};
use gpui::{AssetSource, SharedString};
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder as _, ImageFormat, RgbaImage};
use luxurygram_l10n::contains_legacy_brand;

use crate::asset_catalog::ASSET_ENTRIES;

const BRAND_ICON_256_ICO: &[u8] = include_bytes!("../../../assets/icons/brand/icon256.ico");
const ICON_MANIFEST_TOML: &str = include_str!("../../../assets/icons/manifest.toml");

const ICO_MAGIC_HEADER: [u8; 4] = [0x00, 0x00, 0x01, 0x00];
const DEFAULT_TINT_RGBA: [u8; 4] = [255, 255, 255, 255];

static TINTED_MASK_CACHE: OnceLock<Mutex<HashMap<String, Vec<u8>>>> = OnceLock::new();

fn normalize_asset_key(path: &str) -> &str {
    let trimmed = path.trim_start_matches('/');
    trimmed.strip_prefix("icons/").unwrap_or(trimmed)
}

fn find_asset_bytes(key: &str) -> Option<&'static [u8]> {
    ASSET_ENTRIES
        .iter()
        .find_map(|&(entry_path, bytes)| (entry_path == key).then_some(bytes))
}

fn is_monochrome_ui_png(key: &str) -> bool {
    (key.starts_with("ui/common/") || key.starts_with("ui/luxury/"))
        && std::path::Path::new(key)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

const fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

const fn hex_byte(hi: u8, lo: u8) -> Option<u8> {
    match (hex_nibble(hi), hex_nibble(lo)) {
        (Some(h), Some(l)) => Some((h << 4) | l),
        _ => None,
    }
}

fn parse_tint_rgba(hex: Option<&str>) -> [u8; 4] {
    let Some(raw) = hex else {
        return DEFAULT_TINT_RGBA;
    };
    match raw.as_bytes() {
        [r1, r2, g1, g2, b1, b2] => {
            match (hex_byte(*r1, *r2), hex_byte(*g1, *g2), hex_byte(*b1, *b2)) {
                (Some(r), Some(g), Some(b)) => [r, g, b, 255],
                _ => DEFAULT_TINT_RGBA,
            }
        }
        [r1, r2, g1, g2, b1, b2, a1, a2] => match (
            hex_byte(*r1, *r2),
            hex_byte(*g1, *g2),
            hex_byte(*b1, *b2),
            hex_byte(*a1, *a2),
        ) {
            (Some(r), Some(g), Some(b), Some(a)) => [r, g, b, a],
            _ => DEFAULT_TINT_RGBA,
        },
        _ => DEFAULT_TINT_RGBA,
    }
}

fn has_opaque_black_corners(rgba: &RgbaImage) -> bool {
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return false;
    }
    let max_x = width.saturating_sub(1);
    let max_y = height.saturating_sub(1);
    let corners = [(0, 0), (max_x, 0), (0, max_y), (max_x, max_y)];
    corners
        .into_iter()
        .all(|(x, y)| rgba.get_pixel(x, y).0[3] == 255)
        && corners
            .into_iter()
            .any(|(x, y)| rgba.get_pixel(x, y).0 == [0, 0, 0, 255])
}

fn apply_mask_tint(rgba: &mut RgbaImage, tint: [u8; 4]) {
    let [tint_r, tint_g, tint_b, tint_a] = tint;
    for px in rgba.pixels_mut() {
        let [r, g, b, _] = px.0;
        let luma = r.max(g).max(b);
        let alpha = u8::try_from((u16::from(luma) * u16::from(tint_a)) / 255).unwrap_or(tint_a);
        px.0 = [tint_r, tint_g, tint_b, alpha];
    }
}

fn load_or_tint_ui_png(key: &str, bytes: &[u8], tint: [u8; 4]) -> Result<Option<Vec<u8>>> {
    let [r, g, b, a] = tint;
    let cache_key = format!("{key}#{r:02X}{g:02X}{b:02X}{a:02X}");
    let cache = TINTED_MASK_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let cached = {
        let guard = cache.lock().unwrap_or_else(PoisonError::into_inner);
        guard.get(&cache_key).cloned()
    };
    if let Some(hit) = cached {
        return Ok(Some(hit));
    }

    let decoded = image::load_from_memory_with_format(bytes, ImageFormat::Png)
        .with_context(|| format!("failed decoding UI PNG mask `{key}`"))?;
    let mut rgba = decoded.into_rgba8();
    if !has_opaque_black_corners(&rgba) {
        return Ok(None);
    }

    apply_mask_tint(&mut rgba, tint);
    let mut buf = Vec::new();
    PngEncoder::new(&mut buf)
        .write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            ExtendedColorType::Rgba8,
        )
        .with_context(|| format!("failed encoding tinted UI PNG `{cache_key}`"))?;

    let mut guard = cache.lock().unwrap_or_else(PoisonError::into_inner);
    guard.insert(cache_key, buf.clone());
    drop(guard);
    Ok(Some(buf))
}

/// Verified metadata for the primary `assets/icons/brand/icon256.ico` window icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BrandIconMetadata {
    /// Decoded RGBA image width in pixels.
    pub(crate) width: u32,
    /// Decoded RGBA image height in pixels.
    pub(crate) height: u32,
    /// Embedded `.ico` byte length.
    pub(crate) ico_bytes: usize,
    /// Whether `assets/icons/manifest.toml` passes product branding checks.
    pub(crate) manifest_brand_clean: bool,
}

/// Zero-allocation GPUI [`AssetSource`] serving all compiled-in `LuxuryGram` icon and UI assets.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct LuxuryAssetSource;

impl LuxuryAssetSource {
    /// Constructs the built-in brand [`LuxuryAssetSource`].
    pub(crate) const fn new() -> Self {
        Self
    }
}

impl AssetSource for LuxuryAssetSource {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let (raw_path, tint_hex) = match path.split_once('#') {
            Some((prefix, suffix)) => (prefix, Some(suffix)),
            None => (path, None),
        };
        let key = normalize_asset_key(raw_path);
        let Some(bytes) = find_asset_bytes(key) else {
            return Ok(None);
        };
        if is_monochrome_ui_png(key) {
            let tint = parse_tint_rgba(tint_hex);
            if let Some(tinted) = load_or_tint_ui_png(key, bytes, tint)? {
                return Ok(Some(Cow::Owned(tinted)));
            }
        }
        Ok(Some(Cow::Borrowed(bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let trimmed = path.trim_start_matches('/');
        let mut out = Vec::with_capacity(ASSET_ENTRIES.len() * 2);
        for &(entry_path, _) in &ASSET_ENTRIES {
            let prefixed = format!("icons/{entry_path}");
            if trimmed.is_empty() || prefixed.starts_with(trimmed) {
                out.push(SharedString::from(prefixed));
            }
            if trimmed.is_empty() || entry_path.starts_with(trimmed) {
                out.push(SharedString::from(entry_path));
            }
        }
        Ok(out)
    }
}

/// Decodes `assets/icons/brand/icon256.ico` into an RGBA pixel buffer for [`gpui::WindowOptions::icon`].
///
/// # Errors
///
/// Returns an error if the embedded ICO payload is malformed or decodes to empty dimensions.
pub(crate) fn decode_window_icon() -> Result<Arc<RgbaImage>> {
    let decoded = image::load_from_memory_with_format(BRAND_ICON_256_ICO, ImageFormat::Ico)
        .context("failed decoding assets/icons/brand/icon256.ico")?;
    let rgba = decoded.into_rgba8();
    if rgba.width() == 0 || rgba.height() == 0 {
        bail!("decoded assets/icons/brand/icon256.ico has zero dimensions");
    }
    Ok(Arc::new(rgba))
}

/// Validates embedded `assets/icons/brand/icon256.ico` and brand manifest metadata.
///
/// # Errors
///
/// Returns an error if ICO magic bytes, image decoding, or branding verification fails.
pub(crate) fn verify_embedded_brand_assets() -> Result<BrandIconMetadata> {
    if !BRAND_ICON_256_ICO.starts_with(&ICO_MAGIC_HEADER) {
        bail!("assets/icons/brand/icon256.ico is missing ICO header signature");
    }
    let rgba = decode_window_icon()?;
    let manifest_brand_clean =
        ICON_MANIFEST_TOML.contains("LuxuryGram") && !contains_legacy_brand(ICON_MANIFEST_TOML);
    if !manifest_brand_clean {
        bail!("assets/icons/manifest.toml failed LuxuryGram branding verification");
    }
    Ok(BrandIconMetadata {
        width: rgba.width(),
        height: rgba.height(),
        ico_bytes: BRAND_ICON_256_ICO.len(),
        manifest_brand_clean,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_brand_assets_decode_and_serve_without_legacy_branding() {
        let meta = verify_embedded_brand_assets().expect("brand icon256.ico must verify");
        assert_eq!(meta.ico_bytes, 128_880);
        assert!(meta.width > 0 && meta.height > 0);
        assert!(meta.manifest_brand_clean);

        let source = LuxuryAssetSource::new();
        let listed = source.list("").expect("asset listing must succeed");
        assert_eq!(listed.len(), ASSET_ENTRIES.len() * 2);

        let registry = gpui::AssetRegistry::from(source);
        for required_key in [
            "icons/default/app.png",
            "icons/ui/folders/folders_all.svg",
            "icons/ui/common/close.svg",
            "icons/ui/luxury/ghost.png",
            "icons/ui/common/search.png",
            "brand/icon256.ico",
        ] {
            let loaded = registry
                .load(required_key)
                .unwrap_or_else(|| panic!("AssetRegistry missing required key `{required_key}`"));
            assert!(
                !loaded.is_empty(),
                "embedded asset `{required_key}` must not be empty"
            );
        }

        let base_png = registry
            .load("icons/ui/common/search.png")
            .expect("AssetRegistry missing base search.png");
        let base_img = image::load_from_memory_with_format(&base_png, ImageFormat::Png)
            .expect("base search.png must decode as PNG")
            .into_rgba8();
        assert_eq!(
            base_img.get_pixel(0, 0).0[3],
            0,
            "AssetRegistry search.png corner (0,0) must have transparent background"
        );

        let tinted_bytes = source
            .load("icons/ui/common/search.png#7F91A4")
            .expect("tinted search.png load must not error")
            .expect("tinted search.png must resolve via AssetSource");
        let tinted_img = image::load_from_memory_with_format(&tinted_bytes, ImageFormat::Png)
            .expect("tinted search.png must decode as PNG")
            .into_rgba8();
        assert!(
            tinted_img.width() > 0 && tinted_img.height() > 0,
            "tinted search.png must have non-zero dimensions"
        );
        assert_eq!(
            tinted_img.get_pixel(0, 0).0[3],
            0,
            "tinted search.png corner (0,0) must be transparent"
        );
        assert!(
            tinted_img
                .pixels()
                .all(|px| px.0[..3] == [0x7F, 0x91, 0xA4]),
            "every tinted search.png pixel must carry #7F91A4 RGB"
        );
        assert!(
            tinted_img.pixels().any(|px| px.0[3] >= 200),
            "tinted search.png must contain bright opaque mask pixels"
        );
    }
}
