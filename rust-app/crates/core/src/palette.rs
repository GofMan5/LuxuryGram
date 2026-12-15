//! Adaptive cover-art palette extraction (`ColorCutQuantizer` + Android `Palette` scoring).
//!
//! Ported from `LuxuryGram`'s `color_cut_quantizer.cpp` / `palette.cpp` / `color_utils.cpp`:
//! downsamples source artwork to `112x112` max area, filters out black/white extremes and
//! skin-tone I-line noise, builds a 15-bit RGB555 histogram (`32768` bins), performs
//! population-weighted median-cut quantization up to `16` swatches, and assigns exclusive
//! `LightVibrant`, `Vibrant`, `DarkVibrant`, `LightMuted`, `Muted`, and `DarkMuted` swatches.

use image::{DynamicImage, GenericImageView, RgbaImage, imageops::FilterType};
use luxurygram_design_tokens::wcag_contrast_ratio;

use crate::error::CoreError;
use crate::palette_quant::{quantize_median_cut, rgb_to_hsl, score_palette, should_ignore_hsl};

/// Default maximum pixel area after proportional downsampling (`112 * 112`).
pub const DEFAULT_RESIZE_AREA: u32 = 112 * 112;

/// Default maximum swatch count produced by median-cut quantization.
pub const DEFAULT_MAX_PALETTE_COLORS: usize = 16;

const HISTOGRAM_SIZE: usize = 1 << 15;
const QUANT_MASK: u16 = 31;

/// A single extracted color swatch in `0xAARRGGBB` format with pixel population.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaletteSwatch {
    /// Packed `0xAARRGGBB` color (`alpha = 0xFF`).
    pub argb: u32,
    /// Number of quantized pixels contributing to this swatch.
    pub population: u32,
    /// `[hue (0..=360), saturation (0..=1), lightness (0..=1)]`.
    pub hsl: [f32; 3],
}

impl PaletteSwatch {
    /// Returns the `[r, g, b]` 8-bit channels of this swatch.
    #[must_use]
    pub const fn rgb(self) -> [u8; 3] {
        let [_, r, g, b] = self.argb.to_be_bytes();
        [r, g, b]
    }
}

/// Complete extracted palette for media covers, music players, and adaptive surfaces.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AdaptivePalette {
    /// All quantized swatches ordered by descending population.
    pub swatches: Vec<PaletteSwatch>,
    /// Most populous useful swatch.
    pub dominant: Option<PaletteSwatch>,
    /// Selected vibrant swatch.
    pub vibrant: Option<PaletteSwatch>,
    /// Selected light vibrant swatch.
    pub light_vibrant: Option<PaletteSwatch>,
    /// Selected dark vibrant swatch.
    pub dark_vibrant: Option<PaletteSwatch>,
    /// Selected muted swatch.
    pub muted: Option<PaletteSwatch>,
    /// Selected light muted swatch.
    pub light_muted: Option<PaletteSwatch>,
    /// Selected dark muted swatch.
    pub dark_muted: Option<PaletteSwatch>,
}

impl AdaptivePalette {
    /// Picks black or white foreground (`0xFF00_0000` / `0xFFFF_FFFF`) with highest WCAG contrast.
    #[must_use]
    pub fn contrasting_foreground(background_argb: u32) -> u32 {
        let white = 0xFFFF_FFFF_u32;
        let dark = 0xFF10_1216_u32;
        if wcag_contrast_ratio(white, background_argb) >= wcag_contrast_ratio(dark, background_argb)
        {
            white
        } else {
            dark
        }
    }
}

/// Pure-Rust adaptive median-cut cover quantizer and palette builder.
#[derive(Debug, Clone, Copy)]
pub struct AdaptivePaletteQuantizer {
    /// Maximum pixel area before resizing (`DEFAULT_RESIZE_AREA`).
    pub resize_area: u32,
    /// Target maximum color count (`DEFAULT_MAX_PALETTE_COLORS`).
    pub max_colors: usize,
}

impl Default for AdaptivePaletteQuantizer {
    fn default() -> Self {
        Self {
            resize_area: DEFAULT_RESIZE_AREA,
            max_colors: DEFAULT_MAX_PALETTE_COLORS,
        }
    }
}

impl AdaptivePaletteQuantizer {
    /// Decodes encoded image bytes (PNG/JPEG/WebP/etc.) and extracts an [`AdaptivePalette`].
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::Media`] if the bytes cannot be decoded as an image.
    pub fn from_encoded_bytes(&self, bytes: &[u8]) -> Result<AdaptivePalette, CoreError> {
        let img = image::load_from_memory(bytes).map_err(|err| CoreError::Media {
            component: "palette",
            detail: format!("failed to decode artwork image: {err}"),
        })?;
        Ok(self.from_dynamic_image(&img))
    }

    /// Extracts an [`AdaptivePalette`] from an already decoded [`DynamicImage`].
    #[must_use]
    pub fn from_dynamic_image(&self, img: &DynamicImage) -> AdaptivePalette {
        let (w, h) = img.dimensions();
        if w == 0 || h == 0 {
            return AdaptivePalette::default();
        }
        let area = u64::from(w).saturating_mul(u64::from(h));
        let limit = u64::from(self.resize_area.max(1));
        if area > limit {
            let num = limit.saturating_mul(10_000).isqrt();
            let den = area.saturating_mul(10_000).isqrt().max(1);
            let new_w = u32::try_from((u64::from(w).saturating_mul(num) / den).max(1)).unwrap_or(1);
            let new_h = u32::try_from((u64::from(h).saturating_mul(num) / den).max(1)).unwrap_or(1);
            let resized = img.resize_exact(new_w, new_h, FilterType::Triangle);
            self.from_rgba(&resized.to_rgba8())
        } else {
            self.from_rgba(&img.to_rgba8())
        }
    }

    /// Extracts an [`AdaptivePalette`] directly from an [`RgbaImage`].
    #[must_use]
    pub fn from_rgba(&self, rgba: &RgbaImage) -> AdaptivePalette {
        let max_colors = self.max_colors.max(1);
        let mut histogram = vec![0_u32; HISTOGRAM_SIZE];
        let mut distinct = Vec::new();

        for px in rgba.pixels() {
            let [red, green, blue, alpha] = px.0;
            if alpha < 128 {
                continue;
            }
            let quant = quantize_rgb555(red, green, blue);
            let idx = usize::from(quant);
            if histogram[idx] == 0 {
                let (approx_r, approx_g, approx_b) = approximate_to_rgb888(quant);
                let hsl = rgb_to_hsl(approx_r, approx_g, approx_b);
                if should_ignore_hsl(hsl) {
                    continue;
                }
                distinct.push(quant);
            }
            histogram[idx] = histogram[idx].saturating_add(1);
        }

        if distinct.is_empty() {
            return AdaptivePalette::default();
        }

        let mut swatches = if distinct.len() <= max_colors {
            distinct
                .iter()
                .map(|&quant| {
                    let pop = histogram[usize::from(quant)];
                    let (red, green, blue) = approximate_to_rgb888(quant);
                    build_swatch(red, green, blue, pop)
                })
                .collect()
        } else {
            quantize_median_cut(&mut distinct, &histogram, max_colors)
        };

        swatches.sort_by_key(|swatch| std::cmp::Reverse(swatch.population));
        score_palette(swatches)
    }
}

fn quantize_rgb555(red: u8, green: u8, blue: u8) -> u16 {
    (u16::from(red >> 3) << 10) | (u16::from(green >> 3) << 5) | u16::from(blue >> 3)
}

pub(crate) const fn approximate_to_rgb888(q: u16) -> (u8, u8, u8) {
    let [hi, lo] = q.to_be_bytes();
    let r5 = (hi >> 2) & 0x1F;
    let g5 = ((hi & 0x03) << 3) | (lo >> 5);
    let b5 = lo & 0x1F;
    (
        (r5 << 3) | (r5 >> 2),
        (g5 << 3) | (g5 >> 2),
        (b5 << 3) | (b5 >> 2),
    )
}

pub(crate) const fn quant_red(q: u16) -> u16 {
    (q >> 10) & QUANT_MASK
}

pub(crate) const fn quant_green(q: u16) -> u16 {
    (q >> 5) & QUANT_MASK
}

pub(crate) const fn quant_blue(q: u16) -> u16 {
    q & QUANT_MASK
}

pub(crate) fn build_swatch(r: u8, g: u8, b: u8, population: u32) -> PaletteSwatch {
    let argb = 0xFF00_0000_u32 | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
    PaletteSwatch {
        argb,
        population,
        hsl: rgb_to_hsl(r, g, b),
    }
}
