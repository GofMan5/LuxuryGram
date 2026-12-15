//! Embedded `LuxuryGram` brand icon assets and GPUI [`gpui::AssetSource`] implementation.

use std::borrow::Cow;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use gpui::{AssetSource, SharedString};
use image::{ImageFormat, RgbaImage};
use luxurygram_l10n::contains_legacy_brand;

use crate::asset_catalog::ASSET_ENTRIES;

const BRAND_ICON_256_ICO: &[u8] = include_bytes!("../../../assets/icons/brand/icon256.ico");
const ICON_MANIFEST_TOML: &str = include_str!("../../../assets/icons/manifest.toml");

const ICO_MAGIC_HEADER: [u8; 4] = [0x00, 0x00, 0x01, 0x00];

fn normalize_asset_key(path: &str) -> &str {
    let trimmed = path.trim_start_matches('/');
    trimmed.strip_prefix("icons/").unwrap_or(trimmed)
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
        let key = normalize_asset_key(path);
        let found = ASSET_ENTRIES
            .iter()
            .find_map(|&(entry_path, bytes)| (entry_path == key).then_some(Cow::Borrowed(bytes)));
        Ok(found)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let prefix = normalize_asset_key(path);
        Ok(ASSET_ENTRIES
            .iter()
            .filter_map(|&(entry_path, _)| {
                (prefix.is_empty() || entry_path.starts_with(prefix))
                    .then_some(SharedString::from(entry_path))
            })
            .collect())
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
        assert_eq!(listed.len(), 126);

        let loaded = source
            .load("brand/icon256.ico")
            .expect("asset lookup must succeed")
            .expect("brand/icon256.ico must be embedded");
        assert_eq!(loaded.len(), 128_880);

        for ui_key in [
            "icons/default/app.png",
            "icons/ui/luxury/ghost.png",
            "icons/ui/folders/folders_all.svg",
            "icons/ui/common/search.png",
        ] {
            let payload = source
                .load(ui_key)
                .expect("UI asset lookup must succeed")
                .expect("synced UI asset must be embedded");
            assert!(!payload.is_empty(), "embedded UI asset must not be empty");
        }
    }
}
