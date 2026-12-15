//! Low-level RGBA rasterization primitives and 5x7 glyph drawing for [`crate::message_shot`].

use image::{Rgba, RgbaImage};
use luxurygram_design_tokens::ThemePaletteTokens;
use luxurygram_domain::{EntityKind, EntitySpan, ReactionCount, ToggleState};

#[expect(
    clippy::too_many_arguments,
    reason = "internal rasterizer helper receiving layout coordinates"
)]
pub(crate) fn draw_body_with_spoilers(
    img: &mut RgbaImage,
    x: u32,
    mut y: u32,
    text: &str,
    entities: &[EntitySpan],
    max_chars: usize,
    reveal_spoilers: ToggleState,
    palette: &ThemePaletteTokens,
    fg: Rgba<u8>,
) {
    let reveal = reveal_spoilers == ToggleState::Enabled;
    let mut byte_offset = 0_usize;
    for chunk in text.split('\n') {
        let (mut col, mut start_x) = (0_usize, x);
        for (rel_idx, ch) in chunk.char_indices() {
            if col >= max_chars {
                col = 0;
                start_x = x;
                y += 14;
            }
            let abs_pos = byte_offset + rel_idx;
            let in_spoiler = entities
                .iter()
                .any(|e| e.kind == EntityKind::Spoiler && abs_pos >= e.start && abs_pos < e.end);
            if in_spoiler && !reveal {
                draw_rect(img, start_x, y, 6, 9, rgba_from_token(palette.fg_muted));
            } else {
                if in_spoiler && reveal {
                    draw_rect(img, start_x, y, 6, 9, rgba_from_token(palette.accent));
                }
                draw_glyph_5x7(img, start_x, y + 1, glyph_5x7(ch), fg);
            }
            start_x += 6;
            col += 1;
        }
        byte_offset += chunk.len() + 1;
        y += 14;
    }
}

pub(crate) fn draw_reaction_pills(
    img: &mut RgbaImage,
    bubble_x: u32,
    bubble_w: u32,
    ry: u32,
    reactions: &[ReactionCount],
    chip_bg: Rgba<u8>,
    text_fg: Rgba<u8>,
) {
    let mut rx = bubble_x + 12;
    for reaction in reactions {
        let chip = format!("{} {}", reaction.emoji, reaction.count);
        let cw = u32::try_from(chip.chars().count() * 6 + 12).unwrap_or(32);
        draw_rounded_rect(img, rx, ry, cw, 16, 8, chip_bg);
        draw_ascii_text(img, rx + 6, ry + 5, &chip, text_fg);
        rx = rx.saturating_add(cw + 6);
        if rx + 32 >= bubble_x + bubble_w {
            break;
        }
    }
}

pub(crate) fn wrap_line_count(text: &str, max_chars: usize) -> usize {
    text.split('\n')
        .map(|line| line.chars().count().max(1).div_ceil(max_chars))
        .sum()
}

pub(crate) const fn rgba_from_token(rgba: u32) -> Rgba<u8> {
    let [r, g, b, a] = rgba.to_be_bytes();
    Rgba([r, g, b, a])
}

pub(crate) fn draw_rect(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, color: Rgba<u8>) {
    let (max_x, max_y) = (
        x.saturating_add(w).min(img.width()),
        y.saturating_add(h).min(img.height()),
    );
    for py in y..max_y {
        for px in x..max_x {
            img.put_pixel(px, py, color);
        }
    }
}

pub(crate) fn draw_rounded_rect(
    img: &mut RgbaImage,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    radius: u32,
    color: Rgba<u8>,
) {
    let rad = radius.min(width / 2).min(height / 2);
    let max_x = left.saturating_add(width).min(img.width());
    let max_y = top.saturating_add(height).min(img.height());
    for py in top..max_y {
        for px in left..max_x {
            let dx = if px < left + rad {
                left + rad - px
            } else if px >= left + width - rad {
                px - (left + width - rad - 1)
            } else {
                0
            };
            let dy = if py < top + rad {
                top + rad - py
            } else if py >= top + height - rad {
                py - (top + height - rad - 1)
            } else {
                0
            };
            if dx * dx + dy * dy <= rad * rad {
                img.put_pixel(px, py, color);
            }
        }
    }
}

pub(crate) fn draw_ascii_text(
    img: &mut RgbaImage,
    mut x: u32,
    y: u32,
    text: &str,
    color: Rgba<u8>,
) {
    for ch in text.chars() {
        draw_glyph_5x7(img, x, y, glyph_5x7(ch), color);
        x = x.saturating_add(6);
        if x + 6 >= img.width() {
            break;
        }
    }
}

fn draw_glyph_5x7(img: &mut RgbaImage, x: u32, y: u32, rows: [u8; 7], color: Rgba<u8>) {
    for (row_ix, bits) in rows.iter().enumerate() {
        let py = y.saturating_add(u32::try_from(row_ix).unwrap_or(0));
        if py >= img.height() {
            break;
        }
        for col in 0..5_u32 {
            if ((bits >> (4 - col)) & 1) == 1 {
                let px = x.saturating_add(col);
                if px < img.width() {
                    img.put_pixel(px, py, color);
                }
            }
        }
    }
}

const fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        ' ' => [0; 7],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        'A'..='Z' | 'a'..='z' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        _ => [0x1F, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1F],
    }
}
