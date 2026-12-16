use bytes::Bytes;
use compact_str::CompactString;
use luxurygram_domain::{
    DialogRowFlags, FullMsgId, MediaAttachmentKind, MediaMeta, MessageRecord, MsgFlags, MsgId,
    PeerId, ToggleState, TopicId, TransportDialog,
};
use smallvec::SmallVec;

pub(crate) fn peer(raw: i64) -> PeerId {
    PeerId::try_new(raw).expect("valid peer id")
}

pub(crate) fn msg(raw: i64) -> MsgId {
    MsgId::try_new(raw).expect("valid msg id")
}

pub(crate) fn sample_history(p: PeerId) -> Vec<MessageRecord> {
    vec![
        MessageRecord {
            id: FullMsgId::new(p, msg(11)),
            topic: TopicId::NONE,
            sender: p,
            sender_name: CompactString::const_new("Иван"),
            reply_to: None,
            date_unix: 1_765_000_100,
            edit_date_unix: None,
            flags: MsgFlags::HAS_MEDIA,
            text: CompactString::const_new("Photo caption"),
            entities: SmallVec::new(),
            reactions: SmallVec::new(),
            media: Some(MediaMeta {
                kind: MediaAttachmentKind::Photo,
                mime_type: Some(CompactString::const_new("image/jpeg")),
                ..MediaMeta::default()
            }),
        },
        MessageRecord {
            id: FullMsgId::new(p, msg(12)),
            topic: TopicId::NONE,
            sender: p,
            sender_name: CompactString::const_new("Иван"),
            reply_to: None,
            date_unix: 1_765_000_110,
            edit_date_unix: None,
            flags: MsgFlags::HAS_MEDIA,
            text: CompactString::default(),
            entities: SmallVec::new(),
            reactions: SmallVec::new(),
            media: Some(MediaMeta {
                kind: MediaAttachmentKind::Document,
                file_name: Some(CompactString::const_new("archive.zip")),
                ..MediaMeta::default()
            }),
        },
    ]
}

fn mk_dialog(
    raw_peer: i64,
    title: &'static str,
    preview: &'static str,
    unread: u32,
    flags: DialogRowFlags,
    status: &'static str,
) -> TransportDialog {
    TransportDialog {
        peer: peer(raw_peer),
        topic: TopicId::NONE,
        title: CompactString::const_new(title),
        username: None,
        preview: CompactString::const_new(preview),
        last_message_unix: 1_765_000_200,
        top_message_id: Some(msg(12)),
        unread_count: unread,
        unread_mentions: 0,
        is_pinned: false,
        is_muted: flags.contains(DialogRowFlags::MUTED),
        is_online: flags.contains(DialogRowFlags::ONLINE),
        admin: ToggleState::Disabled,
        folder_ids: vec![0],
        status_label: CompactString::const_new(status),
        dialog_flags: flags,
    }
}

pub(crate) fn sample_dialogs() -> Vec<TransportDialog> {
    vec![
        mk_dialog(
            101,
            "Иван Петров",
            "Привет!\nВторая строка\tтретья",
            2,
            DialogRowFlags::ONLINE | DialogRowFlags::IS_CONTACT,
            "в сети",
        ),
        mk_dialog(
            102,
            "Muted Contact",
            "Muted ping",
            5,
            DialogRowFlags::MUTED | DialogRowFlags::IS_CONTACT,
            "был(а) недавно",
        ),
        mk_dialog(
            103,
            "Archived Chat",
            "Archived",
            9,
            DialogRowFlags::IS_CONTACT | DialogRowFlags::IS_ARCHIVED,
            "был(а) давно",
        ),
    ]
}

pub(crate) fn dummy_bytes() -> Bytes {
    Bytes::from_static(b"jpeg-photo-bytes")
}
