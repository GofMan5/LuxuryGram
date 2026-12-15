//! Pure-Rust `image` PNG `MessageShot` card renderer (anonymous mode, themes, spoilers).

use bitflags::bitflags;
use compact_str::CompactString;
use foldhash::HashMap;
use image::codecs::png::PngEncoder;
use image::{ImageEncoder, Rgba, RgbaImage};
use luxurygram_design_tokens::{PEER_IDENTITY_PALETTE, ThemePaletteTokens, ThemePreset};
use luxurygram_domain::{EntitySpan, PeerId, ReactionCount, ToggleState};
use smallvec::SmallVec;

use crate::error::CoreError;
use crate::message_shot_raster::{
    draw_ascii_text, draw_body_with_spoilers, draw_reaction_pills, draw_rect, draw_rounded_rect,
    rgba_from_token, wrap_line_count,
};

/// Maximum total pixel area permitted for a rendered Message Shot (`16M` pixels).
pub const MAX_MESSAGE_SHOT_PIXELS: u64 = 16 * 1024 * 1024;

bitflags! {
    /// Feature toggles for `MessageShot` card rendering.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct MessageShotFlags: u8 {
        /// Paint theme background behind bubbles (`false` yields transparent canvas).
        const BACKGROUND = 1 << 0;
        /// Render calendar date capsule above messages.
        const DATE = 1 << 1;
        /// Render reaction pills below message bubbles.
        const REACTIONS = 1 << 2;
        /// Render header decorations / peer badges (suppressed in anonymous mode).
        const HEADER_DECORATIONS = 1 << 3;
        /// Colorize reply bars per peer identity.
        const COLORFUL_REPLIES = 1 << 4;
        /// Reveal spoiler text instead of painting spoiler mask blocks.
        const REVEAL_SPOILERS = 1 << 5;
        /// Replace real sender names & avatars with `User 1`, `User 2`, ...
        const ANONYMOUS = 1 << 6;
    }
}

impl Default for MessageShotFlags {
    fn default() -> Self {
        Self::BACKGROUND | Self::HEADER_DECORATIONS | Self::COLORFUL_REPLIES | Self::REVEAL_SPOILERS
    }
}

/// Configuration for rendering a `MessageShot` card ([`render_message_shot_png`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageShotConfig {
    /// Visual feature flags (background, date, reactions, spoilers, anonymous).
    pub flags: MessageShotFlags,
    /// Color theme preset (`ObsidianGold`, `ClassicDark`, `TintedBlue`, `Daylight`).
    pub theme: ThemePreset,
    /// Target output width in pixels (`320..=1600`, default `640`).
    pub width_px: u32,
}

impl Default for MessageShotConfig {
    fn default() -> Self {
        Self {
            flags: MessageShotFlags::default(),
            theme: ThemePreset::ObsidianGold,
            width_px: 640,
        }
    }
}

/// One message included in a `MessageShot` render pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageShotItem {
    /// Sender peer ID (used for consistent color / anonymization numbering).
    pub sender: PeerId,
    /// Display name when not anonymous.
    pub sender_name: CompactString,
    /// Whether this bubble is outgoing (right-aligned).
    pub is_outgoing: bool,
    /// Message text body.
    pub text: String,
    /// Formatting spans (spoilers, etc.).
    pub entities: SmallVec<[EntitySpan; 4]>,
    /// Optional reply snippet.
    pub reply_preview: Option<CompactString>,
    /// Optional reaction pills.
    pub reactions: SmallVec<[ReactionCount; 4]>,
    /// Calendar date string (e.g. `"2026-12-14"`).
    pub date_label: CompactString,
    /// Time string (e.g. `"14:22"`).
    pub time_label: CompactString,
}

/// Deterministic `User 1` / `User 2` anonymizer matching `AnonymousEntry` in `message_shot.cpp`.
#[derive(Debug, Default)]
pub struct AnonymousMapper {
    assigned: HashMap<PeerId, (CompactString, usize)>,
}

impl AnonymousMapper {
    /// Maps `peer` to `(display_name, palette_slot)` in first-seen order.
    pub fn resolve(&mut self, peer: PeerId) -> (CompactString, usize) {
        if let Some(existing) = self.assigned.get(&peer) {
            return existing.clone();
        }
        let idx = self.assigned.len() + 1;
        let label = CompactString::from(format!("User {idx}"));
        let color_ix = idx.wrapping_sub(1) % PEER_IDENTITY_PALETTE.len();
        self.assigned.insert(peer, (label.clone(), color_ix));
        (label, color_ix)
    }
}

/// Rendered RGBA image plus resolved labels (for deterministic verification).
#[derive(Debug, Clone)]
pub struct MessageShotOutput {
    /// Decoded RGBA bitmap.
    pub image: RgbaImage,
    /// Resolved sender names in order of rendered messages (`"User 1"`, `"User 2"`, ... when anonymous).
    pub resolved_senders: Vec<CompactString>,
}

struct ShotPaintCtx<'a> {
    config: MessageShotConfig,
    palette: &'a ThemePaletteTokens,
    pad: u32,
    width: u32,
    max_chars_per_line: usize,
}

/// Renders `items` into an RGBA bitmap using pure-Rust `image` rasterization.
///
/// # Errors
///
/// Returns [`CoreError::Media`] if `items` is empty, width is invalid, or area exceeds 16M px.
pub fn render_message_shot_rgba(
    items: &[MessageShotItem],
    config: MessageShotConfig,
) -> Result<MessageShotOutput, CoreError> {
    if items.is_empty() {
        return Err(CoreError::Media {
            component: "message_shot",
            detail: "cannot render message shot from zero messages".to_owned(),
        });
    }
    let width = config.width_px.clamp(320, 1600);
    let palette = config.theme.palette();
    let pad = 20_u32;
    let show_date = config.flags.contains(MessageShotFlags::DATE);
    let show_reactions = config.flags.contains(MessageShotFlags::REACTIONS);
    let anonymous = config.flags.contains(MessageShotFlags::ANONYMOUS);
    let max_chars_per_line = usize::try_from((width.saturating_sub(pad * 4 + 48)) / 8)
        .unwrap_or(40)
        .max(16);

    let mut anon = AnonymousMapper::default();
    let mut resolved_senders = Vec::with_capacity(items.len());
    let mut item_heights = Vec::with_capacity(items.len());
    for item in items {
        let sender_label = if anonymous {
            anon.resolve(item.sender).0
        } else {
            item.sender_name.clone()
        };
        resolved_senders.push(sender_label);

        let lines = wrap_line_count(&item.text, max_chars_per_line).max(1);
        let mut height_px = 36_u32 + u32::try_from(lines).unwrap_or(1) * 14 + 18;
        if item.reply_preview.is_some() {
            height_px += 24;
        }
        if show_reactions && !item.reactions.is_empty() {
            height_px += 24;
        }
        item_heights.push(height_px);
    }

    let date_banner_h = if show_date { 32_u32 } else { 0 };
    let total_bubbles_h: u32 = item_heights.iter().sum();
    let gaps_h = u32::try_from(items.len().saturating_sub(1)).unwrap_or(0) * 12;
    let total_height = pad * 2 + date_banner_h + total_bubbles_h + gaps_h;
    if u64::from(width).saturating_mul(u64::from(total_height)) > MAX_MESSAGE_SHOT_PIXELS {
        return Err(CoreError::Media {
            component: "message_shot",
            detail: "rendered image exceeds 16M pixel limit".to_owned(),
        });
    }

    let bg_color = if config.flags.contains(MessageShotFlags::BACKGROUND) {
        rgba_from_token(palette.window_bg)
    } else {
        Rgba([0, 0, 0, 0])
    };
    let mut img = RgbaImage::from_pixel(width, total_height, bg_color);
    let mut cursor_y = pad;

    if show_date && let Some(first) = items.first() {
        let pill_w = u32::try_from(first.date_label.len() * 8 + 20).unwrap_or(96);
        let pill_x = (width.saturating_sub(pill_w)) / 2;
        draw_rounded_rect(
            &mut img,
            pill_x,
            cursor_y,
            pill_w,
            22,
            11,
            rgba_from_token(palette.service_pill_bg),
        );
        draw_ascii_text(
            &mut img,
            pill_x + 10,
            cursor_y + 7,
            &first.date_label,
            rgba_from_token(palette.service_pill_fg),
        );
        cursor_y += date_banner_h;
    }

    let ctx = ShotPaintCtx {
        config,
        palette,
        pad,
        width,
        max_chars_per_line,
    };
    for (idx, item) in items.iter().enumerate() {
        paint_shot_bubble(
            &mut img,
            &ctx,
            &mut anon,
            item,
            &resolved_senders[idx],
            cursor_y,
            item_heights[idx],
        );
        cursor_y += item_heights[idx] + 12;
    }

    Ok(MessageShotOutput {
        image: img,
        resolved_senders,
    })
}

fn flag_toggle(flags: MessageShotFlags, bit: MessageShotFlags) -> ToggleState {
    if flags.contains(bit) {
        ToggleState::Enabled
    } else {
        ToggleState::Disabled
    }
}

fn paint_shot_bubble(
    img: &mut RgbaImage,
    ctx: &ShotPaintCtx<'_>,
    anon: &mut AnonymousMapper,
    item: &MessageShotItem,
    sender_label: &str,
    top_y: u32,
    bubble_h: u32,
) {
    let flags = ctx.config.flags;
    let anon_mode = flag_toggle(flags, MessageShotFlags::ANONYMOUS);
    let color_reply = flag_toggle(flags, MessageShotFlags::COLORFUL_REPLIES);
    let spoiler_mode = flag_toggle(flags, MessageShotFlags::REVEAL_SPOILERS);
    let bubble_w = ctx.width.saturating_sub(ctx.pad * 2 + 44).min(460);
    let bubble_x = if item.is_outgoing {
        ctx.width - ctx.pad - bubble_w
    } else {
        ctx.pad + 40
    };
    let color_slot = if anon_mode == ToggleState::Enabled {
        anon.resolve(item.sender).1
    } else {
        usize::try_from(item.sender.get().unsigned_abs()).unwrap_or(0) % PEER_IDENTITY_PALETTE.len()
    };
    let peer_color = PEER_IDENTITY_PALETTE[color_slot];

    if !item.is_outgoing {
        paint_avatar(
            img,
            ctx,
            item,
            top_y,
            bubble_h,
            peer_color.userpic_top,
            anon_mode,
        );
    }

    let bubble_bg = rgba_from_token(if item.is_outgoing {
        ctx.palette.msg_out_bg
    } else {
        ctx.palette.msg_in_bg
    });
    let text_fg = rgba_from_token(if item.is_outgoing {
        ctx.palette.history_text_out_fg
    } else {
        ctx.palette.history_text_in_fg
    });
    draw_rounded_rect(img, bubble_x, top_y, bubble_w, bubble_h, 16, bubble_bg);

    let mut cy = top_y + 10;
    draw_ascii_text(
        img,
        bubble_x + 12,
        cy,
        sender_label,
        rgba_from_token(peer_color.name_fg),
    );
    cy += 16;

    if let Some(reply) = &item.reply_preview {
        paint_reply_quote(
            img,
            bubble_x,
            cy,
            reply,
            peer_color.name_fg,
            ctx.palette.fg_muted,
            color_reply,
        );
        cy += 22;
    }

    draw_body_with_spoilers(
        img,
        bubble_x + 12,
        cy,
        &item.text,
        &item.entities,
        ctx.max_chars_per_line,
        spoiler_mode,
        ctx.palette,
        text_fg,
    );
    let time_fg = rgba_from_token(if item.is_outgoing {
        ctx.palette.msg_out_date_fg
    } else {
        ctx.palette.msg_in_date_fg
    });
    let time_x = bubble_x
        + bubble_w.saturating_sub(u32::try_from(item.time_label.len() * 6 + 12).unwrap_or(42));
    draw_ascii_text(
        img,
        time_x,
        top_y + bubble_h.saturating_sub(14),
        &item.time_label,
        time_fg,
    );

    if flags.contains(MessageShotFlags::REACTIONS) && !item.reactions.is_empty() {
        draw_reaction_pills(
            img,
            bubble_x,
            bubble_w,
            top_y + bubble_h.saturating_sub(24),
            &item.reactions,
            rgba_from_token(ctx.palette.surface_elevated),
            text_fg,
        );
    }
}

fn paint_avatar(
    img: &mut RgbaImage,
    ctx: &ShotPaintCtx<'_>,
    item: &MessageShotItem,
    top_y: u32,
    bubble_h: u32,
    userpic_top: u32,
    anon_mode: ToggleState,
) {
    draw_rounded_rect(
        img,
        ctx.pad,
        top_y + bubble_h.saturating_sub(32),
        32,
        32,
        12,
        rgba_from_token(userpic_top),
    );
    if anon_mode != ToggleState::Enabled
        && let Some(ch) = item.sender_name.chars().next()
    {
        let mut buf = [0_u8; 4];
        draw_ascii_text(
            img,
            ctx.pad + 13,
            top_y + bubble_h.saturating_sub(20),
            ch.encode_utf8(&mut buf),
            rgba_from_token(ctx.palette.fg_on_accent),
        );
    }
}

fn paint_reply_quote(
    img: &mut RgbaImage,
    bubble_x: u32,
    cy: u32,
    reply: &str,
    name_fg: u32,
    fg_muted: u32,
    colorful_replies: ToggleState,
) {
    let bar_color = rgba_from_token(if colorful_replies == ToggleState::Enabled {
        name_fg
    } else {
        fg_muted
    });
    draw_rect(img, bubble_x + 12, cy, 2, 16, bar_color);
    draw_ascii_text(img, bubble_x + 18, cy + 4, reply, rgba_from_token(fg_muted));
}

/// Renders `items` directly to encoded PNG bytes.
///
/// # Errors
///
/// Returns [`CoreError::Media`] if image sizing is invalid or PNG encoding fails.
pub fn render_message_shot_png(
    items: &[MessageShotItem],
    config: MessageShotConfig,
) -> Result<Vec<u8>, CoreError> {
    let output = render_message_shot_rgba(items, config)?;
    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(
            output.image.as_raw(),
            output.image.width(),
            output.image.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|err| CoreError::Media {
            component: "message_shot",
            detail: err.to_string(),
        })?;
    Ok(png_bytes)
}
