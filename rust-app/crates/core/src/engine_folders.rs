//! Telegram `DialogFilter` matching, unread/unmuted badge computation, folder tag pills,
//! single-line dialog preview sanitization, and Russian system/workspace locale auto-detection.

use compact_str::CompactString;
use luxurygram_domain::{DialogFilterFlags, DialogRowFlags, FolderSpec, PeerKind};
use smallvec::SmallVec;

use crate::engine_preview::DialogEntry;

/// Evaluates Telegram Desktop `Filter::contains` rules for `(dialog, folder)`.
#[must_use]
pub(crate) fn matches_folder(dialog: &DialogEntry, folder: &FolderSpec) -> bool {
    if folder.id == 0 {
        return !dialog.flags.contains(DialogRowFlags::IS_ARCHIVED);
    }
    if folder.exclude_peers.contains(&dialog.peer) {
        return false;
    }
    if folder.pinned_peers.contains(&dialog.peer) || folder.include_peers.contains(&dialog.peer) {
        return true;
    }
    if folder.flags.contains(DialogFilterFlags::EXCLUDE_MUTED)
        && dialog.flags.contains(DialogRowFlags::MUTED)
    {
        return false;
    }
    if folder.flags.contains(DialogFilterFlags::EXCLUDE_READ)
        && dialog.unread_count == 0
        && dialog.unread_mentions == 0
    {
        return false;
    }
    if folder.flags.contains(DialogFilterFlags::EXCLUDE_ARCHIVED)
        && dialog.flags.contains(DialogRowFlags::IS_ARCHIVED)
    {
        return false;
    }

    let category_mask = DialogFilterFlags::CONTACTS
        | DialogFilterFlags::NON_CONTACTS
        | DialogFilterFlags::GROUPS
        | DialogFilterFlags::BROADCASTS
        | DialogFilterFlags::BOTS;

    if folder.flags.intersects(category_mask) {
        return matches_category_flags(dialog, folder.flags);
    }

    dialog.folder_ids.contains(&folder.id)
}

#[must_use]
fn matches_category_flags(dialog: &DialogEntry, flags: DialogFilterFlags) -> bool {
    if dialog.flags.contains(DialogRowFlags::IS_BOT) {
        return flags.contains(DialogFilterFlags::BOTS);
    }
    match dialog.peer.kind() {
        PeerKind::User => {
            if dialog.flags.contains(DialogRowFlags::IS_CONTACT) {
                flags.contains(DialogFilterFlags::CONTACTS)
            } else {
                flags.contains(DialogFilterFlags::NON_CONTACTS)
            }
        }
        PeerKind::BasicGroup => flags.contains(DialogFilterFlags::GROUPS),
        PeerKind::ChannelOrSupergroup => {
            if is_broadcast_hint(&dialog.status_label) {
                flags.contains(DialogFilterFlags::BROADCASTS)
            } else if is_group_hint(&dialog.status_label) {
                flags.contains(DialogFilterFlags::GROUPS)
            } else {
                flags.intersects(DialogFilterFlags::GROUPS | DialogFilterFlags::BROADCASTS)
            }
        }
        _ => false,
    }
}

#[must_use]
fn is_broadcast_hint(status_label: &str) -> bool {
    let lower = status_label.to_ascii_lowercase();
    lower.contains("subscriber")
        || lower.contains("channel")
        || status_label.contains("подпис")
        || status_label.contains("канал")
}

#[must_use]
fn is_group_hint(status_label: &str) -> bool {
    let lower = status_label.to_ascii_lowercase();
    lower.contains("member")
        || lower.contains("group")
        || lower.contains("online")
        || status_label.contains("участ")
        || status_label.contains("групп")
        || status_label.contains("в сети")
}

/// Computes `(unread_messages, has_unmuted_unread)` across all dialogs matching `folder`.
#[must_use]
pub(crate) fn compute_folder_badge(dialogs: &[DialogEntry], folder: &FolderSpec) -> (u32, bool) {
    let mut unread_total = 0_u32;
    let mut has_unmuted_unread = false;
    for dialog in dialogs {
        if !matches_folder(dialog, folder) {
            continue;
        }
        unread_total = unread_total.saturating_add(dialog.unread_count);
        if dialog.unread_count > 0 && !dialog.flags.contains(DialogRowFlags::MUTED) {
            has_unmuted_unread = true;
        }
    }
    (unread_total, has_unmuted_unread)
}

/// Collects up to 3 custom folder tag badges `(title, color_id)` matching `dialog`.
#[must_use]
pub(crate) fn collect_dialog_folder_tags(
    dialog: &DialogEntry,
    folders: &[FolderSpec],
) -> SmallVec<[(CompactString, Option<i32>); 3]> {
    let mut tags = SmallVec::new();
    for folder in folders {
        if folder.id == 0 {
            continue;
        }
        if matches_folder(dialog, folder) {
            tags.push((folder.title.clone(), folder.color_id));
            if tags.len() >= 3 {
                break;
            }
        }
    }
    tags
}

/// Collapses `\r`, `\n`, `\t`, and repeated spaces into a crisp single-line preview snippet.
#[must_use]
pub(crate) fn sanitize_single_line(text: &str) -> CompactString {
    let mut out = String::with_capacity(text.len().min(256));
    let mut prev_space = true;
    for ch in text.chars() {
        let mapped = match ch {
            '\r' | '\n' | '\t' => ' ',
            other => other,
        };
        if mapped == ' ' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(mapped);
            prev_space = false;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    CompactString::from(out)
}

/// Checks POSIX/Windows environment locale variables and OS locale for Russian (`ru*`).
#[must_use]
pub(crate) fn detect_system_russian_locale() -> bool {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG", "USERLOCALE"] {
        if let Ok(val) = std::env::var(var)
            && is_russian_locale_tag(&val)
        {
            return true;
        }
    }
    let user_locale = locate_locale::user();
    if is_russian_locale_tag(&user_locale) {
        return true;
    }
    let system_locale = locate_locale::system();
    is_russian_locale_tag(&system_locale)
}

#[must_use]
fn is_russian_locale_tag(tag: &str) -> bool {
    let clean = tag.trim().to_ascii_lowercase();
    clean == "ru" || clean.starts_with("ru-") || clean.starts_with("ru_")
}

/// Returns `true` when fetched dialog or folder titles contain Russian Cyrillic script.
#[must_use]
pub(crate) fn detect_russian_from_workspace(
    dialogs: &[DialogEntry],
    folders: &[FolderSpec],
) -> bool {
    dialogs.iter().any(|d| text_has_cyrillic(&d.title))
        || folders
            .iter()
            .any(|f| f.id != 0 && text_has_cyrillic(&f.title))
}

#[must_use]
fn text_has_cyrillic(text: &str) -> bool {
    text.chars()
        .any(|ch| ('\u{0400}'..='\u{04FF}').contains(&ch))
}

#[cfg(test)]
mod tests {
    use luxurygram_domain::{FolderIcon, PeerId, ToggleState, TopicId};

    use super::*;

    fn mk_dialog(
        peer_raw: i64,
        flags: DialogRowFlags,
        unread: u32,
        status: &str,
        folder_ids: Vec<i32>,
    ) -> DialogEntry {
        DialogEntry {
            peer: PeerId::try_new(peer_raw).expect("valid peer"),
            topic: TopicId::NONE,
            title: CompactString::const_new("Peer"),
            username: None,
            bio: CompactString::default(),
            preview: CompactString::const_new("Hello"),
            time_label: CompactString::const_new("12:00"),
            last_message_unix: 100,
            unread_count: unread,
            unread_mentions: 0,
            flags,
            status_label: CompactString::from(status),
            is_admin: ToggleState::Disabled,
            action_label: None,
            folder_ids,
        }
    }

    fn empty_folder(id: i32, flags: DialogFilterFlags) -> FolderSpec {
        FolderSpec {
            id,
            title: CompactString::const_new("Folder"),
            icon: FolderIcon::Custom(0),
            unread_count: 0,
            has_unmuted_unread: false,
            flags,
            pinned_peers: Vec::new(),
            include_peers: Vec::new(),
            exclude_peers: Vec::new(),
            color_id: Some(2),
        }
    }

    #[test]
    fn matches_folder_honors_telegram_filter_flags_and_exclusions() {
        let contact = mk_dialog(10, DialogRowFlags::IS_CONTACT, 2, "online", vec![0]);
        let stranger_muted = mk_dialog(20, DialogRowFlags::MUTED, 4, "last seen recently", vec![0]);
        let bot = mk_dialog(30, DialogRowFlags::IS_BOT, 1, "bot", vec![0]);
        let channel = mk_dialog(
            -1_001_555_000_001,
            DialogRowFlags::empty(),
            5,
            "12 subscribers",
            vec![0],
        );
        let archived = mk_dialog(
            40,
            DialogRowFlags::IS_ARCHIVED | DialogRowFlags::IS_CONTACT,
            3,
            "",
            vec![1],
        );

        let all = empty_folder(0, DialogFilterFlags::empty());
        assert!(matches_folder(&contact, &all), "All Chats includes main");
        assert!(
            !matches_folder(&archived, &all),
            "All Chats excludes archived"
        );

        let mut personal = empty_folder(
            2,
            DialogFilterFlags::CONTACTS
                | DialogFilterFlags::NON_CONTACTS
                | DialogFilterFlags::EXCLUDE_MUTED,
        );
        personal.pinned_peers.push(bot.peer);
        personal.exclude_peers.push(archived.peer);

        assert!(
            matches_folder(&contact, &personal),
            "contact matches personal"
        );
        assert!(
            !matches_folder(&stranger_muted, &personal),
            "muted excluded"
        );
        assert!(
            matches_folder(&bot, &personal),
            "pinned peer overrides category"
        );
        assert!(
            !matches_folder(&channel, &personal),
            "channel excluded from personal"
        );
        assert!(
            !matches_folder(&archived, &personal),
            "explicit exclude wins"
        );

        let (total_unread, unmuted_unread) = compute_folder_badge(
            &[contact, stranger_muted, bot, channel],
            &empty_folder(
                3,
                DialogFilterFlags::CONTACTS | DialogFilterFlags::NON_CONTACTS,
            ),
        );
        assert_eq!(total_unread, 6, "contacts + non-contacts unread summed");
        assert!(unmuted_unread, "unmuted unread flagged true");
    }

    #[test]
    fn sanitize_single_line_collapses_newlines_and_tabs() {
        let dirty = "  First line\r\nSecond\t\tline\n\nThird line  ";
        assert_eq!(
            sanitize_single_line(dirty),
            "First line Second line Third line",
            "preview text collapses line breaks cleanly"
        );
    }

    #[test]
    fn russian_locale_tag_matches_windows_and_posix_variants() {
        assert!(is_russian_locale_tag("ru"), "bare ru matches");
        assert!(is_russian_locale_tag("ru-RU"), "Windows ru-RU matches");
        assert!(is_russian_locale_tag("ru_RU.UTF-8"), "POSIX ru_RU matches");
        assert!(!is_russian_locale_tag("en-US"), "en-US does not match");
        assert!(
            !is_russian_locale_tag("ro-RO"),
            "Romanian ro-RO does not match"
        );
    }
}
