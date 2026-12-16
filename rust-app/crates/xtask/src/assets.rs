//! Asset synchronization, validation, and manifest generation for `LuxuryGram` icons and branding.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use image::GenericImageView as _;
use luxurygram_domain::AppIconKind;
use luxurygram_l10n::contains_legacy_brand;
use serde::{Deserialize, Serialize};

use crate::workspace::WorkspacePaths;

/// Controls whether asset synchronization writes files or verifies existing synced files read-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SyncMode {
    /// Idempotently write missing or changed assets and regenerate `manifest.toml`.
    Sync,
    /// Verify `assets/icons/` matches upstream sources and `manifest.toml` without modifying disk.
    Check,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AspectPolicy {
    Square,
    AnyPositive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrandAssetFormat {
    Png,
    Ico,
    Svg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UiIconFormat {
    Png,
    Svg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ByteComparison {
    ExactBinary,
    NormalizeTextLineEndings,
}

impl ByteComparison {
    fn for_path(path: &Path) -> Self {
        let Some(ext) = path.extension().and_then(|value| value.to_str()) else {
            return Self::ExactBinary;
        };
        if ext.eq_ignore_ascii_case("toml")
            || ext.eq_ignore_ascii_case("svg")
            || ext.eq_ignore_ascii_case("rs")
        {
            Self::NormalizeTextLineEndings
        } else {
            Self::ExactBinary
        }
    }
}

fn normalize_crlf_to_lf(bytes: &[u8]) -> Cow<'_, [u8]> {
    if !bytes.windows(2).any(|pair| pair == b"\r\n") {
        return Cow::Borrowed(bytes);
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((&first, tail)) = rest.split_first() {
        if first == b'\r' && tail.first() == Some(&b'\n') {
            out.push(b'\n');
            rest = tail.get(1..).unwrap_or_default();
        } else {
            out.push(first);
            rest = tail;
        }
    }
    Cow::Owned(out)
}

fn canonical_bytes<'a>(path: &Path, bytes: &'a [u8]) -> Cow<'a, [u8]> {
    match ByteComparison::for_path(path) {
        ByteComparison::ExactBinary => Cow::Borrowed(bytes),
        ByteComparison::NormalizeTextLineEndings => normalize_crlf_to_lf(bytes),
    }
}

#[derive(Debug, Clone, Copy)]
struct AppIconSpec {
    domain_kind: AppIconKind,
    id: &'static str,
    display_name: &'static str,
    domain_variant: &'static str,
}

#[derive(Debug, Clone, Copy)]
struct BrandAssetSpec {
    id: &'static str,
    target_rel: &'static str,
    source_kind: BrandSourceRoot,
    source_rel: &'static str,
    source_display: &'static str,
    format: BrandAssetFormat,
}

#[derive(Debug, Clone, Copy)]
enum BrandSourceRoot {
    SharedArt,
    LuxuryUiIcons,
}

#[derive(Debug, Clone, Copy)]
struct UiIconSpec {
    id: &'static str,
    category: &'static str,
    target_rel: &'static str,
    source_rel: &'static str,
    format: UiIconFormat,
}

/// Complete catalog of the 12 `LuxuryGram` application icon variants.
const APP_ICON_SPECS: [AppIconSpec; 12] = [
    AppIconSpec {
        domain_kind: AppIconKind::Default,
        id: "default",
        display_name: "LuxuryGram Default",
        domain_variant: "Default",
    },
    AppIconSpec {
        domain_kind: AppIconKind::Alt,
        id: "alt",
        display_name: "LuxuryGram Alt",
        domain_variant: "Alt",
    },
    AppIconSpec {
        domain_kind: AppIconKind::Discord,
        id: "discord",
        display_name: "Discord",
        domain_variant: "Discord",
    },
    AppIconSpec {
        domain_kind: AppIconKind::Spotify,
        id: "spotify",
        display_name: "Spotify",
        domain_variant: "Spotify",
    },
    AppIconSpec {
        domain_kind: AppIconKind::Extera,
        id: "extera",
        display_name: "Extera",
        domain_variant: "Extera",
    },
    AppIconSpec {
        domain_kind: AppIconKind::Nothing,
        id: "nothing",
        display_name: "Nothing",
        domain_variant: "Nothing",
    },
    AppIconSpec {
        domain_kind: AppIconKind::Bard,
        id: "bard",
        display_name: "Bard",
        domain_variant: "Bard",
    },
    AppIconSpec {
        domain_kind: AppIconKind::YaPlus,
        id: "yaplus",
        display_name: "YaPlus",
        domain_variant: "YaPlus",
    },
    AppIconSpec {
        domain_kind: AppIconKind::Win95,
        id: "win95",
        display_name: "Windows 95",
        domain_variant: "Win95",
    },
    AppIconSpec {
        domain_kind: AppIconKind::Chibi,
        id: "chibi",
        display_name: "Chibi",
        domain_variant: "Chibi",
    },
    AppIconSpec {
        domain_kind: AppIconKind::Chibi2,
        id: "chibi2",
        display_name: "Chibi 2",
        domain_variant: "Chibi2",
    },
    AppIconSpec {
        domain_kind: AppIconKind::Extera2,
        id: "extera2",
        display_name: "Extera 2",
        domain_variant: "Extera2",
    },
];

/// Canonical brand logo and player emblem assets for `LuxuryGram`.
const BRAND_ASSET_SPECS: [BrandAssetSpec; 6] = [
    BrandAssetSpec {
        id: "logo_256",
        target_rel: "brand/logo_256.png",
        source_kind: BrandSourceRoot::SharedArt,
        source_rel: "logo_256.png",
        source_display: "Telegram/Resources/art/logo_256.png",
        format: BrandAssetFormat::Png,
    },
    BrandAssetSpec {
        id: "logo_256_no_margin",
        target_rel: "brand/logo_256_no_margin.png",
        source_kind: BrandSourceRoot::SharedArt,
        source_rel: "logo_256_no_margin.png",
        source_display: "Telegram/Resources/art/logo_256_no_margin.png",
        format: BrandAssetFormat::Png,
    },
    BrandAssetSpec {
        id: "icon512",
        target_rel: "brand/icon512.png",
        source_kind: BrandSourceRoot::SharedArt,
        source_rel: "icon512.png",
        source_display: "Telegram/Resources/art/icon512.png",
        format: BrandAssetFormat::Png,
    },
    BrandAssetSpec {
        id: "icon_round512@2x",
        target_rel: "brand/icon_round512@2x.png",
        source_kind: BrandSourceRoot::SharedArt,
        source_rel: "icon_round512@2x.png",
        source_display: "Telegram/Resources/art/icon_round512@2x.png",
        format: BrandAssetFormat::Png,
    },
    BrandAssetSpec {
        id: "icon256_ico",
        target_rel: "brand/icon256.ico",
        source_kind: BrandSourceRoot::SharedArt,
        source_rel: "icon256.ico",
        source_display: "Telegram/Resources/art/icon256.ico",
        format: BrandAssetFormat::Ico,
    },
    BrandAssetSpec {
        id: "nocover",
        target_rel: "brand/nocover.svg",
        source_kind: BrandSourceRoot::LuxuryUiIcons,
        source_rel: "nocover.svg",
        source_display: "Telegram/Resources/icons/luxury/nocover.svg",
        format: BrandAssetFormat::Svg,
    },
];

/// Complete `LuxuryGram` UI, folder, and common icon catalog synced under `assets/icons/ui/`.
const UI_ICON_SPECS: [UiIconSpec; 97] = [
    // --- LuxuryGram signature icons (`ui/luxury/`) ---
    UiIconSpec {
        id: "luxury_burnt",
        category: "luxury",
        target_rel: "ui/luxury/burnt.png",
        source_rel: "luxury/burnt@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_channel",
        category: "luxury",
        target_rel: "ui/luxury/channel.png",
        source_rel: "luxury/channel@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_contacts_mutual",
        category: "luxury",
        target_rel: "ui/luxury/contacts_mutual.png",
        source_rel: "luxury/contacts_mutual@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_edited",
        category: "luxury",
        target_rel: "ui/luxury/edited.png",
        source_rel: "luxury/edited@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_edits_history",
        category: "luxury",
        target_rel: "ui/luxury/edits_history.png",
        source_rel: "luxury/edits_history@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_ghost",
        category: "luxury",
        target_rel: "ui/luxury/ghost.png",
        source_rel: "luxury/ghost@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_ghost_mode_global",
        category: "luxury",
        target_rel: "ui/luxury/ghost_mode_global.png",
        source_rel: "luxury/ghost_mode_global@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_ghost_tray",
        category: "luxury",
        target_rel: "ui/luxury/ghost_tray.png",
        source_rel: "luxury/ghost_tray@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_history_file_plugin",
        category: "luxury",
        target_rel: "ui/luxury/history_file_plugin.png",
        source_rel: "luxury/history_file_plugin@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_lread",
        category: "luxury",
        target_rel: "ui/luxury/lread.png",
        source_rel: "luxury/lread@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_nocover",
        category: "luxury",
        target_rel: "ui/luxury/nocover.svg",
        source_rel: "luxury/nocover.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "luxury_repeat",
        category: "luxury",
        target_rel: "ui/luxury/repeat.png",
        source_rel: "luxury/repeat@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_sread",
        category: "luxury",
        target_rel: "ui/luxury/sread.png",
        source_rel: "luxury/sread@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_streamer",
        category: "luxury",
        target_rel: "ui/luxury/streamer.png",
        source_rel: "luxury/streamer@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_top_bar_admins",
        category: "luxury",
        target_rel: "ui/luxury/top_bar_admins.png",
        source_rel: "luxury/top_bar_admins@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_top_bar_recent_actions",
        category: "luxury",
        target_rel: "ui/luxury/top_bar_recent_actions.png",
        source_rel: "luxury/top_bar_recent_actions@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_to_beginning",
        category: "luxury",
        target_rel: "ui/luxury/to_beginning.png",
        source_rel: "luxury/to_beginning@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_trash_bin",
        category: "luxury",
        target_rel: "ui/luxury/trash_bin.png",
        source_rel: "luxury/trash_bin@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_message_field_attach",
        category: "luxury",
        target_rel: "ui/luxury/message_field/attach.png",
        source_rel: "luxury/message_field/attach@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_message_field_commands",
        category: "luxury",
        target_rel: "ui/luxury/message_field/commands.png",
        source_rel: "luxury/message_field/commands@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_message_field_emoji",
        category: "luxury",
        target_rel: "ui/luxury/message_field/emoji.png",
        source_rel: "luxury/message_field/emoji@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_message_field_ttl",
        category: "luxury",
        target_rel: "ui/luxury/message_field/ttl.png",
        source_rel: "luxury/message_field/ttl@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "luxury_message_field_voice",
        category: "luxury",
        target_rel: "ui/luxury/message_field/voice.png",
        source_rel: "luxury/message_field/voice@2x.png",
        format: UiIconFormat::Png,
    },
    // --- SVG folder icons (`ui/folders/`) ---
    UiIconSpec {
        id: "folder_airplane",
        category: "folders",
        target_rel: "ui/folders/folders_airplane.svg",
        source_rel: "folders/svg/folders_airplane.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_all",
        category: "folders",
        target_rel: "ui/folders/folders_all.svg",
        source_rel: "folders/svg/folders_all.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_book",
        category: "folders",
        target_rel: "ui/folders/folders_book.svg",
        source_rel: "folders/svg/folders_book.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_bots",
        category: "folders",
        target_rel: "ui/folders/folders_bots.svg",
        source_rel: "folders/svg/folders_bots.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_cat",
        category: "folders",
        target_rel: "ui/folders/folders_cat.svg",
        source_rel: "folders/svg/folders_cat.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_channels",
        category: "folders",
        target_rel: "ui/folders/folders_channels.svg",
        source_rel: "folders/svg/folders_channels.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_crown",
        category: "folders",
        target_rel: "ui/folders/folders_crown.svg",
        source_rel: "folders/svg/folders_crown.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_custom",
        category: "folders",
        target_rel: "ui/folders/folders_custom.svg",
        source_rel: "folders/svg/folders_custom.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_edit",
        category: "folders",
        target_rel: "ui/folders/folders_edit.svg",
        source_rel: "folders/svg/folders_edit.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_favorite",
        category: "folders",
        target_rel: "ui/folders/folders_favorite.svg",
        source_rel: "folders/svg/folders_favorite.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_flower",
        category: "folders",
        target_rel: "ui/folders/folders_flower.svg",
        source_rel: "folders/svg/folders_flower.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_game",
        category: "folders",
        target_rel: "ui/folders/folders_game.svg",
        source_rel: "folders/svg/folders_game.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_group",
        category: "folders",
        target_rel: "ui/folders/folders_group.svg",
        source_rel: "folders/svg/folders_group.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_home",
        category: "folders",
        target_rel: "ui/folders/folders_home.svg",
        source_rel: "folders/svg/folders_home.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_light",
        category: "folders",
        target_rel: "ui/folders/folders_light.svg",
        source_rel: "folders/svg/folders_light.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_like",
        category: "folders",
        target_rel: "ui/folders/folders_like.svg",
        source_rel: "folders/svg/folders_like.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_love",
        category: "folders",
        target_rel: "ui/folders/folders_love.svg",
        source_rel: "folders/svg/folders_love.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_mask",
        category: "folders",
        target_rel: "ui/folders/folders_mask.svg",
        source_rel: "folders/svg/folders_mask.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_money",
        category: "folders",
        target_rel: "ui/folders/folders_money.svg",
        source_rel: "folders/svg/folders_money.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_note",
        category: "folders",
        target_rel: "ui/folders/folders_note.svg",
        source_rel: "folders/svg/folders_note.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_palette",
        category: "folders",
        target_rel: "ui/folders/folders_palette.svg",
        source_rel: "folders/svg/folders_palette.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_party",
        category: "folders",
        target_rel: "ui/folders/folders_party.svg",
        source_rel: "folders/svg/folders_party.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_private",
        category: "folders",
        target_rel: "ui/folders/folders_private.svg",
        source_rel: "folders/svg/folders_private.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_setup",
        category: "folders",
        target_rel: "ui/folders/folders_setup.svg",
        source_rel: "folders/svg/folders_setup.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_sport",
        category: "folders",
        target_rel: "ui/folders/folders_sport.svg",
        source_rel: "folders/svg/folders_sport.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_study",
        category: "folders",
        target_rel: "ui/folders/folders_study.svg",
        source_rel: "folders/svg/folders_study.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_trade",
        category: "folders",
        target_rel: "ui/folders/folders_trade.svg",
        source_rel: "folders/svg/folders_trade.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_travel",
        category: "folders",
        target_rel: "ui/folders/folders_travel.svg",
        source_rel: "folders/svg/folders_travel.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_unmuted",
        category: "folders",
        target_rel: "ui/folders/folders_unmuted.svg",
        source_rel: "folders/svg/folders_unmuted.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_unread",
        category: "folders",
        target_rel: "ui/folders/folders_unread.svg",
        source_rel: "folders/svg/folders_unread.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "folder_work",
        category: "folders",
        target_rel: "ui/folders/folders_work.svg",
        source_rel: "folders/svg/folders_work.svg",
        format: UiIconFormat::Svg,
    },
    // --- Common chat, media, player, and settings icons (`ui/common/`) ---
    UiIconSpec {
        id: "common_chats",
        category: "common",
        target_rel: "ui/common/chats.png",
        source_rel: "menu/chats@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_chat",
        category: "common",
        target_rel: "ui/common/chat.png",
        source_rel: "dialogs/dialogs_chat@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_media",
        category: "common",
        target_rel: "ui/common/media.png",
        source_rel: "menu/all_media@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_settings",
        category: "common",
        target_rel: "ui/common/settings.png",
        source_rel: "settings/settings@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_search",
        category: "common",
        target_rel: "ui/common/search.png",
        source_rel: "menu/search@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_top_bar_search",
        category: "common",
        target_rel: "ui/common/top_bar_search.png",
        source_rel: "top_bar_search@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_pin",
        category: "common",
        target_rel: "ui/common/pin.png",
        source_rel: "menu/pin@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_unpin",
        category: "common",
        target_rel: "ui/common/unpin.png",
        source_rel: "menu/unpin@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_mute",
        category: "common",
        target_rel: "ui/common/mute.svg",
        source_rel: "profile/mute.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "common_unmute",
        category: "common",
        target_rel: "ui/common/unmute.svg",
        source_rel: "profile/unmute.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "common_lock",
        category: "common",
        target_rel: "ui/common/lock.png",
        source_rel: "settings/lock@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_forward",
        category: "common",
        target_rel: "ui/common/forward.png",
        source_rel: "menu/forward@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_reply",
        category: "common",
        target_rel: "ui/common/reply.png",
        source_rel: "menu/reply@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_delete",
        category: "common",
        target_rel: "ui/common/delete.png",
        source_rel: "menu/delete@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_copy",
        category: "common",
        target_rel: "ui/common/copy.png",
        source_rel: "menu/copy@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_download",
        category: "common",
        target_rel: "ui/common/download.png",
        source_rel: "menu/download@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_play",
        category: "common",
        target_rel: "ui/common/play.png",
        source_rel: "player/player_play@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_pause",
        category: "common",
        target_rel: "ui/common/pause.png",
        source_rel: "player/player_pause@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_eye",
        category: "common",
        target_rel: "ui/common/eye.png",
        source_rel: "history_views@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_eye_off",
        category: "common",
        target_rel: "ui/common/eye_off.svg",
        source_rel: "wallet/eye_off.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "common_check",
        category: "common",
        target_rel: "ui/common/check.svg",
        source_rel: "toast/check.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "common_check_sent",
        category: "common",
        target_rel: "ui/common/check_sent.png",
        source_rel: "dialogs/dialogs_sent@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_checks",
        category: "common",
        target_rel: "ui/common/checks.png",
        source_rel: "dialogs/dialogs_received@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_menu",
        category: "common",
        target_rel: "ui/common/menu.svg",
        source_rel: "wallet/menu_bars.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "common_back",
        category: "common",
        target_rel: "ui/common/back.png",
        source_rel: "info/info_back@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_close",
        category: "common",
        target_rel: "ui/common/close.svg",
        source_rel: "send_media/send_media_cross.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "common_send",
        category: "common",
        target_rel: "ui/common/send.png",
        source_rel: "chat/input_send@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_translate",
        category: "common",
        target_rel: "ui/common/translate.png",
        source_rel: "menu/translate@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_select",
        category: "common",
        target_rel: "ui/common/select.png",
        source_rel: "menu/select@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_archive",
        category: "common",
        target_rel: "ui/common/archive.png",
        source_rel: "menu/archive@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_stealth",
        category: "common",
        target_rel: "ui/common/stealth.png",
        source_rel: "menu/stealth@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_down_arrow",
        category: "common",
        target_rel: "ui/common/down_arrow.png",
        source_rel: "history_down_arrow@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_call",
        category: "common",
        target_rel: "ui/common/call.png",
        source_rel: "top_bar_call@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "common_profile",
        category: "common",
        target_rel: "ui/common/profile.png",
        source_rel: "top_bar_profile@2x.png",
        format: UiIconFormat::Png,
    },
    UiIconSpec {
        id: "section_chat",
        category: "common",
        target_rel: "ui/common/section_chat.svg",
        source_rel: "folders/svg/section_chat.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "section_folders",
        category: "common",
        target_rel: "ui/common/section_folders.svg",
        source_rel: "folders/svg/section_folders.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "section_info",
        category: "common",
        target_rel: "ui/common/section_info.svg",
        source_rel: "folders/svg/section_info.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "section_language",
        category: "common",
        target_rel: "ui/common/section_language.svg",
        source_rel: "folders/svg/section_language.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "section_notifications",
        category: "common",
        target_rel: "ui/common/section_notifications.svg",
        source_rel: "folders/svg/section_notifications.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "section_privacy",
        category: "common",
        target_rel: "ui/common/section_privacy.svg",
        source_rel: "folders/svg/section_privacy.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "section_settings",
        category: "common",
        target_rel: "ui/common/section_settings.svg",
        source_rel: "folders/svg/section_settings.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "section_stickers",
        category: "common",
        target_rel: "ui/common/section_stickers.svg",
        source_rel: "folders/svg/section_stickers.svg",
        format: UiIconFormat::Svg,
    },
    UiIconSpec {
        id: "intro_qr_plane",
        category: "common",
        target_rel: "ui/common/intro_qr_plane.png",
        source_rel: "intro_qr_plane@3x.png",
        format: UiIconFormat::Png,
    },
];

/// Machine-readable manifest describing all synced `LuxuryGram` icons and brand assets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AssetManifest {
    /// Manifest format version (`1`).
    pub(crate) schema_version: u32,
    /// Product brand identity (`"LuxuryGram"`).
    pub(crate) product: String,
    /// Upstream icon source directory relative to repository root.
    pub(crate) source_root: String,
    /// Total synced app icon variants (`12`).
    pub(crate) total_app_icons: usize,
    /// Total synced brand logo assets (`6`).
    pub(crate) total_brand_assets: usize,
    /// Total synced UI, folder, and common icons (`97`).
    pub(crate) total_ui_icons: usize,
    /// Ordered metadata for all 12 app icon variants.
    pub(crate) app_icons: Vec<AppIconManifestEntry>,
    /// Ordered metadata for brand logos and fallback artwork.
    pub(crate) brand_assets: Vec<BrandAssetManifestEntry>,
    /// Ordered metadata for synced UI, folder, and common icons.
    pub(crate) ui_icons: Vec<UiIconManifestEntry>,
}

/// Manifest entry for a single `LuxuryGram` app icon variant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AppIconManifestEntry {
    /// Variant slug matching `Telegram/Resources/art/luxury/<id>/`.
    pub(crate) id: String,
    /// Human-readable name displayed in the Appearance picker.
    pub(crate) display_name: String,
    /// Corresponding `luxurygram_domain::AppIconKind` variant name.
    pub(crate) domain_variant: String,
    /// Relative path under `assets/icons/` for the preview artwork (`<id>/app.png` or `<id>/app.svg`).
    pub(crate) preview_path: String,
    /// Preview artwork format (`"png"` or `"svg"`).
    pub(crate) preview_format: String,
    /// Natural artwork width in pixels or SVG viewBox units.
    pub(crate) width: u32,
    /// Natural artwork height in pixels or SVG viewBox units.
    pub(crate) height: u32,
    /// Whether the artwork carries an alpha channel or transparent vector canvas.
    pub(crate) has_alpha: bool,
    /// Byte length of the preview artwork file.
    pub(crate) preview_bytes: usize,
    /// BLAKE3 digest of the preview artwork file.
    pub(crate) preview_blake3: String,
    /// Relative path under `assets/icons/` for the multi-resolution Windows `.ico`.
    pub(crate) ico_path: String,
    /// Byte length of the `.ico` file.
    pub(crate) ico_bytes: usize,
    /// BLAKE3 digest of the `.ico` file.
    pub(crate) ico_blake3: String,
    /// Embedded icon resolutions ordered by directory entry (`"16x16"`, ..., `"256x256"`).
    pub(crate) ico_sizes: Vec<String>,
}

/// Manifest entry for a brand logo or fallback artwork file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BrandAssetManifestEntry {
    /// Logical identifier (`"logo_256"`, `"icon512"`, etc.).
    pub(crate) id: String,
    /// Relative path under `assets/icons/`.
    pub(crate) path: String,
    /// Upstream repository source path.
    pub(crate) source_path: String,
    /// Asset format (`"png"`, `"ico"`, or `"svg"`).
    pub(crate) format: String,
    /// Natural width (`256` for `.ico` max frame).
    pub(crate) width: u32,
    /// Natural height.
    pub(crate) height: u32,
    /// Whether the asset has transparency.
    pub(crate) has_alpha: bool,
    /// File length in bytes.
    pub(crate) bytes: usize,
    /// BLAKE3 hex digest.
    pub(crate) blake3: String,
    /// Embedded resolutions for `.ico` assets; empty for single-frame `.png`/`.svg`.
    pub(crate) ico_sizes: Vec<String>,
}

/// Manifest entry for a synced UI, folder, or common icon under `assets/icons/ui/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct UiIconManifestEntry {
    /// Logical identifier (e.g. `"luxury_ghost"`, `"folder_all"`, `"common_search"`).
    pub(crate) id: String,
    /// Category (`"luxury"`, `"folders"`, or `"common"`).
    pub(crate) category: String,
    /// Relative path under `assets/icons/`.
    pub(crate) path: String,
    /// Upstream source path relative to `Telegram/Resources/icons/`.
    pub(crate) source_path: String,
    /// Asset format (`"png"` or `"svg"`).
    pub(crate) format: String,
    /// Natural width in pixels or SVG viewBox units.
    pub(crate) width: u32,
    /// Natural height in pixels or SVG viewBox units.
    pub(crate) height: u32,
    /// Whether the asset has transparency.
    pub(crate) has_alpha: bool,
    /// File length in bytes.
    pub(crate) bytes: usize,
    /// BLAKE3 hex digest.
    pub(crate) blake3: String,
}

/// Summary returned after syncing or verifying `assets/icons/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AssetSyncReport {
    /// Number of app icon variants validated (`12`).
    pub(crate) app_icon_count: usize,
    /// Number of brand logo assets validated (`6`).
    pub(crate) brand_asset_count: usize,
    /// Number of UI/folder/common icons validated (`97`).
    pub(crate) ui_icon_count: usize,
    /// Number of files newly written or updated during sync (`0` when already up to date).
    pub(crate) files_written: usize,
    /// Number of files already identical on disk.
    pub(crate) files_unchanged: usize,
    /// Path to generated `manifest.toml`.
    pub(crate) manifest_path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RasterMeta {
    width: u32,
    height: u32,
    has_alpha: bool,
}

/// Maps a domain [`AppIconKind`] to its canonical `assets/icons/<id>` slug.
pub(crate) fn domain_icon_id(kind: AppIconKind) -> Option<&'static str> {
    match kind {
        AppIconKind::Default => Some("default"),
        AppIconKind::Alt => Some("alt"),
        AppIconKind::Discord => Some("discord"),
        AppIconKind::Spotify => Some("spotify"),
        AppIconKind::Extera => Some("extera"),
        AppIconKind::Nothing => Some("nothing"),
        AppIconKind::Bard => Some("bard"),
        AppIconKind::YaPlus => Some("yaplus"),
        AppIconKind::Win95 => Some("win95"),
        AppIconKind::Chibi => Some("chibi"),
        AppIconKind::Chibi2 => Some("chibi2"),
        AppIconKind::Extera2 => Some("extera2"),
        _ => None,
    }
}

/// Synchronizes (or checks read-only) `rust-app/assets/icons/` against upstream sources.
///
/// # Errors
///
/// Returns an error if any upstream asset is missing, fails image/SVG/ICO validation, leaks
/// legacy `AyuGram` branding, or (in [`SyncMode::Check`]) differs from `assets/icons/`.
pub(crate) fn sync_assets(paths: &WorkspacePaths, mode: SyncMode) -> Result<AssetSyncReport> {
    if !paths.luxury_art_root.is_dir() {
        bail!(
            "upstream luxury art directory not found: {}",
            paths.luxury_art_root.display()
        );
    }

    let mut files_written = 0_usize;
    let mut files_unchanged = 0_usize;
    let mut expected_rel_paths = BTreeSet::new();

    let app_icons = sync_app_icons(
        paths,
        mode,
        &mut expected_rel_paths,
        &mut files_written,
        &mut files_unchanged,
    )?;
    let brand_assets = sync_brand_assets(
        paths,
        mode,
        &mut expected_rel_paths,
        &mut files_written,
        &mut files_unchanged,
    )?;
    let ui_icons = sync_ui_icons(
        paths,
        mode,
        &mut expected_rel_paths,
        &mut files_written,
        &mut files_unchanged,
    )?;

    let manifest = AssetManifest {
        schema_version: 1,
        product: "LuxuryGram".to_owned(),
        source_root: "Telegram/Resources/art/luxury".to_owned(),
        total_app_icons: app_icons.len(),
        total_brand_assets: brand_assets.len(),
        total_ui_icons: ui_icons.len(),
        app_icons,
        brand_assets,
        ui_icons,
    };

    let manifest_toml =
        toml::to_string_pretty(&manifest).context("failed serializing asset manifest")?;
    if has_legacy_brand_leak(&manifest_toml) {
        bail!("legacy AyuGram brand token detected in generated asset manifest");
    }

    let manifest_path = paths.assets_icons_dir.join("manifest.toml");
    sync_single_file(
        &manifest_path,
        manifest_toml.as_bytes(),
        mode,
        &mut files_written,
        &mut files_unchanged,
    )?;
    expected_rel_paths.insert("manifest.toml".to_owned());

    verify_no_unexpected_files(&paths.assets_icons_dir, &expected_rel_paths)?;

    let app_src_dir = paths.rust_app_root.join("crates").join("app").join("src");
    if app_src_dir.is_dir() {
        let catalog_source = render_app_asset_catalog(&expected_rel_paths);
        let mut catalog_written = 0_usize;
        let mut catalog_unchanged = 0_usize;
        sync_single_file(
            &app_src_dir.join("asset_catalog.rs"),
            catalog_source.as_bytes(),
            mode,
            &mut catalog_written,
            &mut catalog_unchanged,
        )?;
    }

    Ok(AssetSyncReport {
        app_icon_count: manifest.total_app_icons,
        brand_asset_count: manifest.total_brand_assets,
        ui_icon_count: manifest.total_ui_icons,
        files_written,
        files_unchanged,
        manifest_path,
    })
}

fn render_app_asset_catalog(expected_rel_paths: &BTreeSet<String>) -> String {
    use std::fmt::Write as _;

    let asset_paths: Vec<&str> = expected_rel_paths
        .iter()
        .map(String::as_str)
        .filter(|rel| *rel != "manifest.toml")
        .collect();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "//! Embedded `LuxuryGram` application, brand, and UI icon catalog (`{}` verified assets).\n",
        asset_paths.len()
    );
    let _ = writeln!(
        out,
        "/// Static slice of `(relative_asset_path, bytes)` entries compiled into the binary."
    );
    let _ = writeln!(
        out,
        "pub(crate) const ASSET_ENTRIES: [(&str, &[u8]); {}] = [",
        asset_paths.len()
    );
    for rel in asset_paths {
        let _ = writeln!(out, "    (");
        let _ = writeln!(out, "        \"{rel}\",");
        let _ = writeln!(
            out,
            "        include_bytes!(\"../../../assets/icons/{rel}\"),"
        );
        let _ = writeln!(out, "    ),");
    }
    let _ = writeln!(out, "];");
    out
}

fn sync_app_icons(
    paths: &WorkspacePaths,
    mode: SyncMode,
    expected_rel_paths: &mut BTreeSet<String>,
    files_written: &mut usize,
    files_unchanged: &mut usize,
) -> Result<Vec<AppIconManifestEntry>> {
    let mut app_icons = Vec::with_capacity(APP_ICON_SPECS.len());

    for spec in APP_ICON_SPECS {
        if domain_icon_id(spec.domain_kind) != Some(spec.id) {
            bail!(
                "domain AppIconKind mapping mismatch for `{}`",
                spec.domain_variant
            );
        }

        let src_dir = paths.luxury_art_root.join(spec.id);
        if !src_dir.is_dir() {
            bail!("missing app icon directory: {}", src_dir.display());
        }

        let (preview_file, preview_format, preview_bytes, preview_meta) =
            read_and_validate_preview(&src_dir)?;

        let ico_src = src_dir.join("app_icon.ico");
        let ico_bytes =
            fs::read(&ico_src).with_context(|| format!("failed reading {}", ico_src.display()))?;
        let ico_sizes = validate_ico(&ico_src, &ico_bytes)?;

        let preview_rel = format!("{}/{preview_file}", spec.id);
        let ico_rel = format!("{}/app_icon.ico", spec.id);

        sync_single_file(
            &paths.assets_icons_dir.join(&preview_rel),
            &preview_bytes,
            mode,
            files_written,
            files_unchanged,
        )?;
        sync_single_file(
            &paths.assets_icons_dir.join(&ico_rel),
            &ico_bytes,
            mode,
            files_written,
            files_unchanged,
        )?;

        expected_rel_paths.insert(preview_rel.clone());
        expected_rel_paths.insert(ico_rel.clone());

        app_icons.push(AppIconManifestEntry {
            id: spec.id.to_owned(),
            display_name: spec.display_name.to_owned(),
            domain_variant: spec.domain_variant.to_owned(),
            preview_path: preview_rel,
            preview_format: preview_format.to_owned(),
            width: preview_meta.width,
            height: preview_meta.height,
            has_alpha: preview_meta.has_alpha,
            preview_bytes: preview_bytes.len(),
            preview_blake3: blake3::hash(&preview_bytes).to_hex().to_string(),
            ico_path: ico_rel,
            ico_bytes: ico_bytes.len(),
            ico_blake3: blake3::hash(&ico_bytes).to_hex().to_string(),
            ico_sizes,
        });
    }

    Ok(app_icons)
}

fn read_and_validate_preview(
    src_dir: &Path,
) -> Result<(&'static str, &'static str, Vec<u8>, RasterMeta)> {
    let png_src = src_dir.join("app.png");
    let svg_src = src_dir.join("app.svg");
    match (png_src.is_file(), svg_src.is_file()) {
        (true, false) => {
            let bytes = fs::read(&png_src)
                .with_context(|| format!("failed reading {}", png_src.display()))?;
            let meta = validate_png(&png_src, &bytes, AspectPolicy::Square)?;
            Ok(("app.png", "png", bytes, meta))
        }
        (false, true) => {
            let raw = fs::read(&svg_src)
                .with_context(|| format!("failed reading {}", svg_src.display()))?;
            let bytes = canonical_bytes(&svg_src, &raw).into_owned();
            let meta = validate_svg(&svg_src, &bytes, AspectPolicy::Square)?;
            Ok(("app.svg", "svg", bytes, meta))
        }
        (true, true) => {
            bail!(
                "ambiguous preview artwork in {} (both app.png and app.svg present)",
                src_dir.display()
            );
        }
        (false, false) => {
            bail!(
                "missing preview artwork (app.png or app.svg) in {}",
                src_dir.display()
            );
        }
    }
}

fn sync_brand_assets(
    paths: &WorkspacePaths,
    mode: SyncMode,
    expected_rel_paths: &mut BTreeSet<String>,
    files_written: &mut usize,
    files_unchanged: &mut usize,
) -> Result<Vec<BrandAssetManifestEntry>> {
    let mut brand_assets = Vec::with_capacity(BRAND_ASSET_SPECS.len());
    for spec in BRAND_ASSET_SPECS {
        let src_path = match spec.source_kind {
            BrandSourceRoot::SharedArt => paths.shared_art_root.join(spec.source_rel),
            BrandSourceRoot::LuxuryUiIcons => paths.luxury_ui_icons_root.join(spec.source_rel),
        };
        let raw = fs::read(&src_path)
            .with_context(|| format!("failed reading brand asset {}", src_path.display()))?;
        let bytes = canonical_bytes(&src_path, &raw);

        let (format_str, meta, ico_sizes) = match spec.format {
            BrandAssetFormat::Png => (
                "png",
                validate_png(&src_path, &bytes, AspectPolicy::Square)?,
                Vec::new(),
            ),
            BrandAssetFormat::Svg => (
                "svg",
                validate_svg(&src_path, &bytes, AspectPolicy::Square)?,
                Vec::new(),
            ),
            BrandAssetFormat::Ico => {
                let sizes = validate_ico(&src_path, &bytes)?;
                (
                    "ico",
                    RasterMeta {
                        width: 256,
                        height: 256,
                        has_alpha: true,
                    },
                    sizes,
                )
            }
        };

        sync_single_file(
            &paths.assets_icons_dir.join(spec.target_rel),
            &bytes,
            mode,
            files_written,
            files_unchanged,
        )?;
        expected_rel_paths.insert(spec.target_rel.to_owned());

        brand_assets.push(BrandAssetManifestEntry {
            id: spec.id.to_owned(),
            path: spec.target_rel.to_owned(),
            source_path: spec.source_display.to_owned(),
            format: format_str.to_owned(),
            width: meta.width,
            height: meta.height,
            has_alpha: meta.has_alpha,
            bytes: bytes.len(),
            blake3: blake3::hash(&bytes).to_hex().to_string(),
            ico_sizes,
        });
    }
    Ok(brand_assets)
}

fn sync_ui_icons(
    paths: &WorkspacePaths,
    mode: SyncMode,
    expected_rel_paths: &mut BTreeSet<String>,
    files_written: &mut usize,
    files_unchanged: &mut usize,
) -> Result<Vec<UiIconManifestEntry>> {
    let mut ui_icons = Vec::with_capacity(UI_ICON_SPECS.len());
    for spec in UI_ICON_SPECS {
        let src_path = paths.shared_ui_icons_root.join(spec.source_rel);
        let raw = fs::read(&src_path)
            .with_context(|| format!("failed reading UI icon {}", src_path.display()))?;
        let bytes = canonical_bytes(&src_path, &raw);

        let (format_str, meta) = match spec.format {
            UiIconFormat::Png => (
                "png",
                validate_png(&src_path, &bytes, AspectPolicy::AnyPositive)?,
            ),
            UiIconFormat::Svg => (
                "svg",
                validate_svg(&src_path, &bytes, AspectPolicy::AnyPositive)?,
            ),
        };

        sync_single_file(
            &paths.assets_icons_dir.join(spec.target_rel),
            &bytes,
            mode,
            files_written,
            files_unchanged,
        )?;
        expected_rel_paths.insert(spec.target_rel.to_owned());

        ui_icons.push(UiIconManifestEntry {
            id: spec.id.to_owned(),
            category: spec.category.to_owned(),
            path: spec.target_rel.to_owned(),
            source_path: format!("Telegram/Resources/icons/{}", spec.source_rel),
            format: format_str.to_owned(),
            width: meta.width,
            height: meta.height,
            has_alpha: meta.has_alpha,
            bytes: bytes.len(),
            blake3: blake3::hash(&bytes).to_hex().to_string(),
        });
    }
    Ok(ui_icons)
}

/// Verifies `rust-app/assets/icons/manifest.toml` and all synced files on disk against upstream.
///
/// # Errors
///
/// Returns an error if `manifest.toml` is missing/corrupt, checksums fail, or upstream differs.
pub(crate) fn verify_synced_assets(paths: &WorkspacePaths) -> Result<AssetManifest> {
    let _report = sync_assets(paths, SyncMode::Check)?;

    let manifest_path = paths.assets_icons_dir.join("manifest.toml");
    let raw_manifest = fs::read_to_string(&manifest_path)
        .with_context(|| format!("failed reading {}", manifest_path.display()))?;
    if has_legacy_brand_leak(&raw_manifest) {
        bail!(
            "legacy AyuGram brand leak found in {}",
            manifest_path.display()
        );
    }

    let manifest: AssetManifest = toml::from_str(&raw_manifest)
        .with_context(|| format!("failed parsing {}", manifest_path.display()))?;
    if manifest.schema_version != 1 {
        bail!(
            "unexpected manifest schema_version {}",
            manifest.schema_version
        );
    }
    if manifest.product != "LuxuryGram" {
        bail!("unexpected manifest product `{}`", manifest.product);
    }
    if manifest.app_icons.len() != APP_ICON_SPECS.len() {
        bail!(
            "expected {} app icons in manifest, found {}",
            APP_ICON_SPECS.len(),
            manifest.app_icons.len()
        );
    }
    if manifest.brand_assets.len() != BRAND_ASSET_SPECS.len() {
        bail!(
            "expected {} brand assets in manifest, found {}",
            BRAND_ASSET_SPECS.len(),
            manifest.brand_assets.len()
        );
    }
    if manifest.ui_icons.len() != UI_ICON_SPECS.len() {
        bail!(
            "expected {} UI icons in manifest, found {}",
            UI_ICON_SPECS.len(),
            manifest.ui_icons.len()
        );
    }

    for entry in &manifest.app_icons {
        verify_manifest_file_hash(
            &paths.assets_icons_dir.join(&entry.preview_path),
            entry.preview_bytes,
            &entry.preview_blake3,
        )?;
        verify_manifest_file_hash(
            &paths.assets_icons_dir.join(&entry.ico_path),
            entry.ico_bytes,
            &entry.ico_blake3,
        )?;
    }

    for entry in &manifest.brand_assets {
        verify_manifest_file_hash(
            &paths.assets_icons_dir.join(&entry.path),
            entry.bytes,
            &entry.blake3,
        )?;
    }

    for entry in &manifest.ui_icons {
        verify_manifest_file_hash(
            &paths.assets_icons_dir.join(&entry.path),
            entry.bytes,
            &entry.blake3,
        )?;
    }

    Ok(manifest)
}

fn verify_manifest_file_hash(path: &Path, expected_len: usize, expected_hash: &str) -> Result<()> {
    let raw = fs::read(path).with_context(|| format!("missing synced asset {}", path.display()))?;
    let bytes = canonical_bytes(path, &raw);
    if bytes.len() != expected_len {
        bail!(
            "asset size mismatch for {}: expected {expected_len}, found {}",
            path.display(),
            bytes.len()
        );
    }
    let actual_hash = blake3::hash(bytes.as_ref()).to_hex().to_string();
    if actual_hash != expected_hash {
        bail!(
            "asset BLAKE3 mismatch for {}: expected {expected_hash}, found {actual_hash}",
            path.display()
        );
    }
    Ok(())
}

fn sync_single_file(
    dest: &Path,
    expected_bytes: &[u8],
    mode: SyncMode,
    written: &mut usize,
    unchanged: &mut usize,
) -> Result<()> {
    let canonical_expected = canonical_bytes(dest, expected_bytes);
    if dest.is_file() {
        let existing =
            fs::read(dest).with_context(|| format!("failed reading {}", dest.display()))?;
        if canonical_bytes(dest, &existing).as_ref() == canonical_expected.as_ref() {
            *unchanged += 1;
            return Ok(());
        }
        if mode == SyncMode::Check {
            bail!(
                "synced asset out of date (run `cargo run -p xtask -- sync-assets`): {}",
                dest.display()
            );
        }
    } else if mode == SyncMode::Check {
        bail!(
            "missing synced asset (run `cargo run -p xtask -- sync-assets`): {}",
            dest.display()
        );
    }

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed creating directory {}", parent.display()))?;
    }
    fs::write(dest, canonical_expected.as_ref())
        .with_context(|| format!("failed writing {}", dest.display()))?;
    *written += 1;
    Ok(())
}

fn verify_no_unexpected_files(root: &Path, expected_rel_paths: &BTreeSet<String>) -> Result<()> {
    if !root.is_dir() {
        bail!("assets directory does not exist: {}", root.display());
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in
            fs::read_dir(&dir).with_context(|| format!("failed reading {}", dir.display()))?
        {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .context("unexpected path prefix")?
                .to_string_lossy()
                .replace('\\', "/");
            if !expected_rel_paths.contains(&rel) {
                bail!(
                    "unexpected stray file inside synced assets directory: {}",
                    path.display()
                );
            }
        }
    }
    Ok(())
}

fn validate_png(path: &Path, bytes: &[u8], aspect: AspectPolicy) -> Result<RasterMeta> {
    const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.get(..8) != Some(&PNG_MAGIC) {
        bail!("invalid PNG signature in {}", path.display());
    }

    scan_png_text_chunks(path, bytes)?;

    let decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .with_context(|| format!("failed decoding PNG {}", path.display()))?;
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 || (aspect == AspectPolicy::Square && width != height) {
        bail!(
            "PNG {} has invalid dimensions {width}x{height} for policy {aspect:?}",
            path.display()
        );
    }

    Ok(RasterMeta {
        width,
        height,
        has_alpha: decoded.color().has_alpha(),
    })
}

fn scan_png_text_chunks(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut cursor = 8_usize;
    while cursor + 12 <= bytes.len() {
        let len_bytes: [u8; 4] = bytes
            .get(cursor..cursor + 4)
            .and_then(|s| s.try_into().ok())
            .context("truncated PNG chunk length")?;
        let chunk_len =
            usize::try_from(u32::from_be_bytes(len_bytes)).context("PNG chunk length overflow")?;
        let chunk_type = bytes
            .get(cursor + 4..cursor + 8)
            .context("truncated PNG chunk type")?;
        let data_start = cursor + 8;
        let data_end = data_start
            .checked_add(chunk_len)
            .context("PNG chunk offset overflow")?;
        let data = bytes
            .get(data_start..data_end)
            .with_context(|| format!("truncated PNG chunk payload in {}", path.display()))?;

        if matches!(chunk_type, b"tEXt" | b"iTXt" | b"zTXt") {
            let text = String::from_utf8_lossy(data);
            if has_legacy_brand_leak(&text) {
                bail!(
                    "legacy AyuGram metadata found in PNG chunk of {}",
                    path.display()
                );
            }
        }

        cursor = data_end.checked_add(4).context("PNG CRC offset overflow")?;
        if chunk_type == b"IEND" {
            break;
        }
    }
    Ok(())
}

fn validate_svg(path: &Path, bytes: &[u8], aspect: AspectPolicy) -> Result<RasterMeta> {
    let text = std::str::from_utf8(bytes)
        .with_context(|| format!("SVG {} is not valid UTF-8", path.display()))?;
    if has_legacy_brand_leak(text) {
        bail!(
            "legacy AyuGram branding leak found in SVG {}",
            path.display()
        );
    }

    let lower = text.to_ascii_lowercase();
    if !lower.contains("<svg") || !lower.contains("</svg>") {
        bail!("invalid SVG root markup in {}", path.display());
    }
    if lower.contains("<script") {
        bail!("forbidden <script> element in SVG {}", path.display());
    }
    if has_disallowed_http_url(&lower) {
        bail!(
            "forbidden external HTTP(S) reference in SVG {}",
            path.display()
        );
    }

    let (width, height) = parse_svg_viewbox_dimensions(text, aspect)
        .with_context(|| format!("invalid or missing viewBox in {}", path.display()))?;

    Ok(RasterMeta {
        width,
        height,
        has_alpha: true,
    })
}

fn has_disallowed_http_url(lower: &str) -> bool {
    let mut search_from = 0_usize;
    while let Some(rel) = lower[search_from..].find("http") {
        let idx = search_from + rel;
        let rest = &lower[idx..];
        if rest.starts_with("http://") || rest.starts_with("https://") {
            let allowed = rest.starts_with("http://www.w3.org/2000/svg")
                || rest.starts_with("http://www.w3.org/1999/xlink");
            if !allowed {
                return true;
            }
        }
        search_from = idx + 4;
    }
    false
}

fn parse_svg_viewbox_dimensions(svg: &str, aspect: AspectPolicy) -> Result<(u32, u32)> {
    let marker = "viewBox=\"";
    let start = svg
        .find(marker)
        .map(|idx| idx + marker.len())
        .context("missing viewBox attribute")?;
    let end = svg[start..]
        .find('"')
        .map(|rel| start + rel)
        .context("unterminated viewBox attribute")?;
    let raw = &svg[start..end];
    let nums: Vec<&str> = raw
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|part| !part.is_empty())
        .collect();
    if nums.len() != 4 {
        bail!("expected 4 viewBox components, found `{raw}`");
    }
    let width = parse_positive_dimension(nums[2], "width")?;
    let height = parse_positive_dimension(nums[3], "height")?;
    if width == 0 || height == 0 || (aspect == AspectPolicy::Square && width != height) {
        bail!("SVG viewBox dimensions {width}x{height} violate aspect policy {aspect:?}");
    }
    Ok((width, height))
}

fn parse_positive_dimension(raw: &str, label: &str) -> Result<u32> {
    if let Ok(int_val) = raw.parse::<u32>() {
        return Ok(int_val);
    }
    let float_val = raw
        .parse::<f64>()
        .with_context(|| format!("invalid viewBox {label} `{raw}`"))?;
    if !float_val.is_finite() || float_val <= 0.0 || float_val > f64::from(u32::MAX) {
        bail!("out-of-range viewBox {label} `{raw}`");
    }
    format!("{:.0}", float_val.round())
        .parse::<u32>()
        .with_context(|| format!("failed rounding viewBox {label} `{raw}`"))
}

fn validate_ico(path: &Path, bytes: &[u8]) -> Result<Vec<String>> {
    if bytes.len() < 6 {
        bail!("ICO file too small: {}", path.display());
    }
    let reserved = u16::from_le_bytes([bytes[0], bytes[1]]);
    let ico_type = u16::from_le_bytes([bytes[2], bytes[3]]);
    let count = usize::from(u16::from_le_bytes([bytes[4], bytes[5]]));
    if reserved != 0 || ico_type != 1 || count == 0 {
        bail!("invalid ICO header in {}", path.display());
    }
    let dir_end = 6_usize + count * 16;
    if bytes.len() < dir_end {
        bail!("truncated ICO directory table in {}", path.display());
    }

    let mut sizes = Vec::with_capacity(count);
    for idx in 0..count {
        let base = 6 + idx * 16;
        let width = if bytes[base] == 0 {
            256_u32
        } else {
            u32::from(bytes[base])
        };
        let height = if bytes[base + 1] == 0 {
            256_u32
        } else {
            u32::from(bytes[base + 1])
        };
        let size_bytes = u32::from_le_bytes([
            bytes[base + 8],
            bytes[base + 9],
            bytes[base + 10],
            bytes[base + 11],
        ]);
        let offset = u32::from_le_bytes([
            bytes[base + 12],
            bytes[base + 13],
            bytes[base + 14],
            bytes[base + 15],
        ]);
        let end = usize::try_from(offset)?
            .checked_add(usize::try_from(size_bytes)?)
            .context("ICO entry offset overflow")?;
        if end > bytes.len() {
            bail!("ICO entry {idx} exceeds file bounds in {}", path.display());
        }
        sizes.push(format!("{width}x{height}"));
    }

    if !sizes.iter().any(|s| s == "256x256") {
        bail!("ICO {} missing required 256x256 entry", path.display());
    }

    let _decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Ico)
        .with_context(|| format!("failed decoding ICO payload {}", path.display()))?;

    Ok(sizes)
}

/// Returns `true` if `text` leaks legacy `AyuGram` / standalone `ayu` brand tokens.
pub(crate) fn has_legacy_brand_leak(text: &str) -> bool {
    if contains_legacy_brand(text) {
        return true;
    }

    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut idx = 0_usize;
    while idx < bytes.len() {
        if let Some(rel) = lower[idx..].find("ayu") {
            let pos = idx + rel;
            let prev_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
            let after = pos + 3;
            let next_ok = after >= bytes.len() || !bytes[after].is_ascii_alphanumeric();
            if prev_ok && next_ok {
                return true;
            }
            idx = after;
        } else {
            break;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{
        APP_ICON_SPECS, AspectPolicy, BRAND_ASSET_SPECS, SyncMode, UI_ICON_SPECS, canonical_bytes,
        domain_icon_id, has_legacy_brand_leak, sync_assets, validate_svg, verify_synced_assets,
    };
    use crate::workspace::WorkspacePaths;
    use luxurygram_domain::AppIconKind;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock after epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "luxurygram-xtask-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn app_icon_and_ui_icon_catalogs_cover_all_variants_cleanly() {
        assert_eq!(APP_ICON_SPECS.len(), 12, "expected 12 app icon variants");
        assert_eq!(BRAND_ASSET_SPECS.len(), 6, "expected 6 brand assets");
        assert_eq!(
            UI_ICON_SPECS.len(),
            97,
            "expected 97 UI/folder/common icons"
        );

        let all_kinds = [
            AppIconKind::Default,
            AppIconKind::Alt,
            AppIconKind::Discord,
            AppIconKind::Spotify,
            AppIconKind::Extera,
            AppIconKind::Nothing,
            AppIconKind::Bard,
            AppIconKind::YaPlus,
            AppIconKind::Win95,
            AppIconKind::Chibi,
            AppIconKind::Chibi2,
            AppIconKind::Extera2,
        ];
        for (idx, kind) in all_kinds.into_iter().enumerate() {
            assert_eq!(
                domain_icon_id(kind),
                Some(APP_ICON_SPECS[idx].id),
                "AppIconKind variant order mismatch at index {idx}"
            );
            assert!(
                !has_legacy_brand_leak(APP_ICON_SPECS[idx].display_name),
                "display_name leaked legacy brand: {}",
                APP_ICON_SPECS[idx].display_name
            );
        }
    }

    #[test]
    fn legacy_brand_detector_catches_ayugram_without_false_positives() {
        assert!(
            has_legacy_brand_leak("AyuGram Desktop"),
            "must detect AyuGram"
        );
        assert!(
            has_legacy_brand_leak("art/ayu/default"),
            "must detect standalone ayu segment"
        );
        assert!(
            !has_legacy_brand_leak("LuxuryGram Default layout"),
            "must not false-positive on layout or LuxuryGram"
        );
    }

    #[test]
    fn svg_validator_rejects_scripts_external_urls_and_ayu_leaks() {
        let clean = br#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><rect width="24" height="24"/></svg>"#;
        let meta = validate_svg(&PathBuf::from("clean.svg"), clean, AspectPolicy::Square)
            .expect("valid svg");
        assert_eq!(meta.width, 24, "svg width mismatch");
        assert_eq!(meta.height, 24, "svg height mismatch");

        let leaky = br#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><!-- AyuGram --></svg>"#;
        assert!(
            validate_svg(&PathBuf::from("leaky.svg"), leaky, AspectPolicy::Square).is_err(),
            "must reject AyuGram comment in SVG"
        );

        let scripted = br#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
        assert!(
            validate_svg(&PathBuf::from("script.svg"), scripted, AspectPolicy::Square).is_err(),
            "must reject <script> in SVG"
        );

        let external = br#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><image href="https://evil.example/a.png"/></svg>"#;
        assert!(
            validate_svg(&PathBuf::from("ext.svg"), external, AspectPolicy::Square).is_err(),
            "must reject external https URL in SVG"
        );
    }

    #[test]
    fn sync_assets_is_idempotent_and_detects_drift_or_stray_files() {
        let real = WorkspacePaths::discover().expect("discover repo");
        let tmp_rust = unique_temp_dir("assets-sync");
        let isolated = WorkspacePaths::from_roots(real.repo_root, tmp_rust.clone());
        let isolated_app_src = isolated
            .rust_app_root
            .join("crates")
            .join("app")
            .join("src");
        fs::create_dir_all(&isolated_app_src).expect("create isolated crates/app/src");

        let first = sync_assets(&isolated, SyncMode::Sync).expect("first sync");
        assert_eq!(first.app_icon_count, 12, "must sync 12 app icons");
        assert_eq!(first.brand_asset_count, 6, "must sync 6 brand assets");
        assert_eq!(first.ui_icon_count, 97, "must sync 97 UI icons");
        assert!(first.files_written > 0, "first sync must write assets");

        let second = sync_assets(&isolated, SyncMode::Sync).expect("second sync");
        assert_eq!(
            second.files_written, 0,
            "second sync must be idempotent (0 writes)"
        );
        assert_eq!(
            second.files_unchanged,
            12 * 2 + 6 + 97 + 1,
            "all 128 synced files must remain unchanged"
        );

        let manifest = verify_synced_assets(&isolated).expect("verify synced manifest");
        assert_eq!(
            manifest.app_icons.len(),
            12,
            "manifest must contain 12 app icons"
        );
        assert_eq!(
            manifest.ui_icons.len(),
            97,
            "manifest must contain 97 UI icons"
        );

        // Simulate Windows Git core.autocrlf=true checkout by converting text assets to CRLF.
        let manifest_path = isolated.assets_icons_dir.join("manifest.toml");
        let manifest_crlf = fs::read_to_string(&manifest_path)
            .expect("read manifest.toml")
            .replace("\r\n", "\n")
            .replace('\n', "\r\n");
        fs::write(&manifest_path, manifest_crlf.as_bytes()).expect("write CRLF manifest.toml");

        let svg_path = isolated.assets_icons_dir.join("alt").join("app.svg");
        let svg_crlf = fs::read_to_string(&svg_path)
            .expect("read alt/app.svg")
            .replace("\r\n", "\n")
            .replace('\n', "\r\n");
        fs::write(&svg_path, svg_crlf.as_bytes()).expect("write CRLF alt/app.svg");

        let catalog_path = isolated_app_src.join("asset_catalog.rs");
        let catalog_crlf = fs::read_to_string(&catalog_path)
            .expect("read asset_catalog.rs")
            .replace("\r\n", "\n")
            .replace('\n', "\r\n");
        fs::write(&catalog_path, catalog_crlf.as_bytes()).expect("write CRLF asset_catalog.rs");

        assert!(
            sync_assets(&isolated, SyncMode::Check).is_ok(),
            "check mode must tolerate CRLF line endings on manifest.toml, SVG, and .rs files"
        );
        verify_synced_assets(&isolated)
            .expect("verify_synced_assets must tolerate CRLF line endings on text files");

        // Corrupt one synced icon in Check mode -> must fail.
        let corrupted = isolated.assets_icons_dir.join("alt").join("app.svg");
        fs::write(&corrupted, b"<svg/>").expect("corrupt synced file");
        assert!(
            sync_assets(&isolated, SyncMode::Check).is_err(),
            "check mode must reject modified asset"
        );

        // Re-sync restores exact contents, then add a stray file -> must fail.
        let repaired = sync_assets(&isolated, SyncMode::Sync).expect("repair sync");
        assert_eq!(repaired.files_written, 1, "expected 1 repaired file");
        let stray = isolated.assets_icons_dir.join("stray.txt");
        fs::write(&stray, b"stray").expect("write stray file");
        assert!(
            sync_assets(&isolated, SyncMode::Check).is_err(),
            "check mode must reject unexpected stray files"
        );

        fs::remove_dir_all(&tmp_rust).expect("cleanup temp dir");
    }

    #[test]
    fn canonical_bytes_normalizes_text_but_preserves_binary_assets() {
        let crlf_text = b"key = \"value\"\r\nline2\rsolo\r\n";
        assert_eq!(
            canonical_bytes(Path::new("manifest.toml"), crlf_text).as_ref(),
            b"key = \"value\"\nline2\rsolo\n",
            "TOML text comparison must normalize CRLF to LF without altering bare CR"
        );
        assert_eq!(
            canonical_bytes(Path::new("alt/app.svg"), crlf_text).as_ref(),
            b"key = \"value\"\nline2\rsolo\n",
            "SVG text comparison must normalize CRLF to LF"
        );
        assert_eq!(
            canonical_bytes(Path::new("src/asset_catalog.rs"), crlf_text).as_ref(),
            b"key = \"value\"\nline2\rsolo\n",
            "Generated Rust asset catalog comparison must normalize CRLF to LF"
        );

        let binary_with_crlf = b"\x89PNG\r\n\x1a\npayload\r\n";
        assert_eq!(
            canonical_bytes(Path::new("default/app.png"), binary_with_crlf).as_ref(),
            binary_with_crlf,
            "PNG comparison must remain byte-exact"
        );
        assert_eq!(
            canonical_bytes(Path::new("default/app_icon.ico"), binary_with_crlf).as_ref(),
            binary_with_crlf,
            "ICO comparison must remain byte-exact"
        );
    }
}
