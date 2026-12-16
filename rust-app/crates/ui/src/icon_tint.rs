//! On-demand BGRA8 pixel tinting and `Arc<RenderImage>` cache for monochrome UI PNG masks.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use gpui::{App, ImageCacheError, ImageSource, RenderImage, Rgba, SharedString};
use smallvec::SmallVec;

type TintCacheMap = HashMap<(&'static str, [u8; 4]), Arc<RenderImage>>;

static TINTED_UI_PNG_CACHE: OnceLock<Mutex<TintCacheMap>> = OnceLock::new();

pub(crate) fn is_tintable_ui_png(path: &str) -> bool {
    let normalized = path.trim_start_matches('/');
    (normalized.starts_with("icons/ui/common/") || normalized.starts_with("icons/ui/luxury/"))
        && std::path::Path::new(normalized)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

fn channel_to_u8(unit: f32) -> u8 {
    let clamped = unit.clamp(0.0, 1.0) * 255.0;
    let mut byte = 0_u8;
    for bit in [128_u8, 64, 32, 16, 8, 4, 2, 1] {
        let cand = byte | bit;
        if f32::from(cand) <= clamped + 0.5 {
            byte = cand;
        }
    }
    byte
}

fn rgba_to_bytes(color: Rgba) -> [u8; 4] {
    [
        channel_to_u8(color.color.red),
        channel_to_u8(color.color.green),
        channel_to_u8(color.color.blue),
        channel_to_u8(color.alpha),
    ]
}

fn has_opaque_black_corners(rgba: &image::RgbaImage) -> bool {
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

pub(crate) fn tint_rgba_to_bgra_image(
    mut rgba: image::RgbaImage,
    tint: [u8; 4],
) -> image::RgbaImage {
    let [tint_r, tint_g, tint_b, tint_a] = tint;
    let black_corners = has_opaque_black_corners(&rgba);
    for px_mut in rgba.chunks_exact_mut(4) {
        let src_alpha = if black_corners {
            px_mut[0].max(px_mut[1]).max(px_mut[2])
        } else {
            px_mut[3]
        };
        let out_alpha =
            u8::try_from((u16::from(src_alpha) * u16::from(tint_a)) / 255).unwrap_or(tint_a);
        // GPUI RenderImage frames consume BGRA8 pixel byte order.
        px_mut[0] = tint_b;
        px_mut[1] = tint_g;
        px_mut[2] = tint_r;
        px_mut[3] = out_alpha;
    }
    rgba
}

fn load_or_tint_ui_render_image(
    path: &'static str,
    tint: [u8; 4],
    cx: &App,
) -> Result<Arc<RenderImage>, ImageCacheError> {
    let cache = TINTED_UI_PNG_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&(path, tint))
        .cloned()
    {
        return Ok(hit);
    }

    let Some(bytes) = cx.assets().load(path) else {
        return Err(ImageCacheError::Asset(SharedString::from(path)));
    };
    let decoded = match image::load_from_memory_with_format(&bytes, image::ImageFormat::Png) {
        Ok(img_data) => img_data.into_rgba8(),
        Err(err) => return Err(ImageCacheError::Image(Arc::new(err))),
    };
    let bgra = tint_rgba_to_bgra_image(decoded, tint);
    let rendered = Arc::new(RenderImage::new(SmallVec::from_elem(
        image::Frame::new(bgra),
        1,
    )));
    let _ = cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert((path, tint), Arc::clone(&rendered));
    Ok(rendered)
}

pub(crate) fn build_raster_icon_source(path: &'static str, color: Rgba) -> ImageSource {
    if is_tintable_ui_png(path) {
        let tint = rgba_to_bytes(color);
        ImageSource::Custom(Arc::new(move |_window, cx| {
            Some(load_or_tint_ui_render_image(path, tint, cx))
        }))
    } else {
        ImageSource::from(path)
    }
}
