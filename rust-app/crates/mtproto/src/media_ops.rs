//! Real `MTProto` media metadata extraction, streaming uploads/downloads, and peer avatars.

use std::path::Path;

use bytes::Bytes;
use compact_str::CompactString;
use grammers_client::Client;
use grammers_client::media::{Downloadable, Media, PhotoSize};
use grammers_tl_types as tl;
use luxurygram_domain::{
    DomainError, FullMsgId, MediaAttachmentKind, MediaDownloadOutput, MediaMeta, MsgId, PeerId,
    PeerKind, SendSoundOverride, TopicId, TransportTransferProgress,
};
use tokio::fs::File;
use tokio::io::AsyncSeekExt;

use crate::MtprotoError;
use crate::client::{map_invocation_error, tl_peer_to_domain};
use crate::client_ops::{extract_sent_msg_id, input_peer_to_channel, next_random_id};

const MAX_UPLOAD_BYTES: u64 = 2_000 * 1024 * 1024;
const PHOTO_UPLOAD_THRESHOLD_BYTES: usize = 10 * 1024 * 1024;
const MAX_INMEMORY_MEDIA_BYTES: usize = 256 * 1024 * 1024;
const MAX_AVATAR_BYTES: usize = 8 * 1024 * 1024;

/// Extracts rich [`MediaMeta`] (photo, video, voice, audio, sticker, document, webpage, album)
/// from a raw Telegram Layer 233 [`tl::types::Message`].
pub fn extract_media_meta(msg: &tl::types::Message) -> Option<MediaMeta> {
    let raw_media = msg.media.as_ref()?;
    extract_meta_from_tl_media(raw_media, msg.grouped_id)
}

fn extract_meta_from_tl_media(
    media: &tl::enums::MessageMedia,
    album_group_id: Option<i64>,
) -> Option<MediaMeta> {
    match media {
        tl::enums::MessageMedia::Photo(p) => extract_photo_meta(p, album_group_id),
        tl::enums::MessageMedia::Document(d) => extract_document_meta(d, album_group_id),
        tl::enums::MessageMedia::WebPage(wp) => extract_webpage_meta(wp, album_group_id),
        _ => None,
    }
}

fn extract_photo_meta(
    photo_media: &tl::types::MessageMediaPhoto,
    album_group_id: Option<i64>,
) -> Option<MediaMeta> {
    let Some(tl::enums::Photo::Photo(photo)) = photo_media.photo.as_ref() else {
        return None;
    };
    let (width, height, size_bytes, thumb) = summarize_photo_sizes(&photo.sizes);
    Some(MediaMeta {
        kind: MediaAttachmentKind::Photo,
        file_name: Some(CompactString::from(format!("photo_{}.jpg", photo.id))),
        size_bytes,
        mime_type: Some(CompactString::const_new("image/jpeg")),
        duration_secs: None,
        width,
        height,
        waveform: None,
        webpage_title: None,
        webpage_description: None,
        webpage_url: None,
        album_group_id,
        thumbnail_bytes: thumb,
    })
}

fn extract_document_meta(
    doc_media: &tl::types::MessageMediaDocument,
    album_group_id: Option<i64>,
) -> Option<MediaMeta> {
    let Some(tl::enums::Document::Document(doc)) = doc_media.document.as_ref() else {
        return None;
    };
    let mut kind = MediaAttachmentKind::Document;
    let mut file_name: Option<CompactString> = None;
    let mut duration_secs: Option<u32> = None;
    let mut width: Option<u32> = None;
    let mut height: Option<u32> = None;
    let mut waveform: Option<Vec<u8>> = None;

    for attr in &doc.attributes {
        match attr {
            tl::enums::DocumentAttribute::Filename(name) => {
                if !name.file_name.trim().is_empty() {
                    file_name = Some(CompactString::from(name.file_name.as_str()));
                }
            }
            tl::enums::DocumentAttribute::Sticker(_) => {
                kind = MediaAttachmentKind::Sticker;
            }
            tl::enums::DocumentAttribute::Video(v) => {
                kind = if v.round_message {
                    MediaAttachmentKind::VideoNote
                } else {
                    MediaAttachmentKind::Video
                };
                duration_secs = duration_f64_to_u32(v.duration);
                width = u32::try_from(v.w).ok().filter(|&x| x > 0);
                height = u32::try_from(v.h).ok().filter(|&x| x > 0);
            }
            tl::enums::DocumentAttribute::Audio(a) => {
                kind = if a.voice {
                    MediaAttachmentKind::Voice
                } else {
                    MediaAttachmentKind::Document
                };
                duration_secs = u32::try_from(a.duration).ok();
                waveform.clone_from(&a.waveform);
                if file_name.is_none()
                    && let Some(title) = a.title.as_deref().filter(|s| !s.is_empty())
                {
                    let formatted = match a.performer.as_deref().filter(|s| !s.is_empty()) {
                        Some(artist) => format!("{artist} - {title}"),
                        None => title.to_owned(),
                    };
                    file_name = Some(CompactString::from(formatted));
                }
            }
            tl::enums::DocumentAttribute::ImageSize(img) => {
                if width.is_none() {
                    width = u32::try_from(img.w).ok().filter(|&x| x > 0);
                }
                if height.is_none() {
                    height = u32::try_from(img.h).ok().filter(|&x| x > 0);
                }
            }
            tl::enums::DocumentAttribute::Animated
                if matches!(kind, MediaAttachmentKind::Document) =>
            {
                kind = MediaAttachmentKind::Video;
            }
            _ => {}
        }
    }

    let (_, _, _, thumb) = doc
        .thumbs
        .as_deref()
        .map_or((None, None, None, None), summarize_photo_sizes);

    Some(MediaMeta {
        kind,
        file_name,
        size_bytes: u64::try_from(doc.size).ok(),
        mime_type: (!doc.mime_type.is_empty()).then(|| CompactString::from(doc.mime_type.as_str())),
        duration_secs,
        width,
        height,
        waveform,
        webpage_title: None,
        webpage_description: None,
        webpage_url: None,
        album_group_id,
        thumbnail_bytes: thumb,
    })
}

fn extract_webpage_meta(
    wp_media: &tl::types::MessageMediaWebPage,
    album_group_id: Option<i64>,
) -> Option<MediaMeta> {
    let tl::enums::WebPage::Page(page) = &wp_media.webpage else {
        return None;
    };
    let thumb = page.photo.as_ref().and_then(|p| match p {
        tl::enums::Photo::Photo(photo) => summarize_photo_sizes(&photo.sizes).3,
        tl::enums::Photo::Empty(_) => None,
    });
    let title = page
        .title
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| page.site_name.as_deref().filter(|s| !s.is_empty()))
        .map(CompactString::from);

    Some(MediaMeta {
        kind: MediaAttachmentKind::WebPage,
        file_name: None,
        size_bytes: None,
        mime_type: None,
        duration_secs: page.duration.and_then(|d| u32::try_from(d).ok()),
        width: None,
        height: None,
        waveform: None,
        webpage_title: title,
        webpage_description: page
            .description
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(CompactString::from),
        webpage_url: if !page.url.is_empty() {
            Some(page.url.clone())
        } else if !page.display_url.is_empty() {
            Some(page.display_url.clone())
        } else {
            None
        },
        album_group_id,
        thumbnail_bytes: thumb,
    })
}

fn summarize_photo_sizes(
    sizes: &[tl::enums::PhotoSize],
) -> (Option<u32>, Option<u32>, Option<u64>, Option<Bytes>) {
    let mut best_w: Option<u32> = None;
    let mut best_h: Option<u32> = None;
    let mut best_bytes: Option<u64> = None;
    let mut thumb: Option<Bytes> = None;

    for item in sizes {
        match item {
            tl::enums::PhotoSize::Size(sz) => {
                let s = u64::try_from(sz.size).ok();
                if s >= best_bytes {
                    best_bytes = s;
                    best_w = u32::try_from(sz.w).ok().filter(|&v| v > 0);
                    best_h = u32::try_from(sz.h).ok().filter(|&v| v > 0);
                }
            }
            tl::enums::PhotoSize::Progressive(prog) => {
                let s = prog
                    .sizes
                    .iter()
                    .copied()
                    .max()
                    .and_then(|n| u64::try_from(n).ok());
                if s >= best_bytes {
                    best_bytes = s;
                    best_w = u32::try_from(prog.w).ok().filter(|&v| v > 0);
                    best_h = u32::try_from(prog.h).ok().filter(|&v| v > 0);
                }
            }
            tl::enums::PhotoSize::PhotoCachedSize(cached) => {
                if thumb.is_none() && !cached.bytes.is_empty() {
                    thumb = Some(Bytes::copy_from_slice(&cached.bytes));
                }
                if best_w.is_none() {
                    best_w = u32::try_from(cached.w).ok().filter(|&v| v > 0);
                    best_h = u32::try_from(cached.h).ok().filter(|&v| v > 0);
                }
            }
            tl::enums::PhotoSize::PhotoStrippedSize(stripped) => {
                if !stripped.bytes.is_empty() {
                    thumb = expand_stripped_jpeg(&stripped.bytes);
                }
            }
            tl::enums::PhotoSize::Empty(_) | tl::enums::PhotoSize::PhotoPathSize(_) => {}
        }
    }
    (best_w, best_h, best_bytes, thumb)
}

fn duration_f64_to_u32(secs: f64) -> Option<u32> {
    if !secs.is_finite() || secs <= 0.0 {
        return None;
    }
    format!("{:.0}", secs.clamp(0.0, f64::from(u32::MAX)))
        .parse::<u32>()
        .ok()
        .filter(|&v| v > 0)
}

/// Uploads a local file from `file_path` and transmits `messages.sendMedia`.
///
/// # Errors
///
/// Returns [`DomainError`] if `file_path` cannot be opened, exceeds `2 GiB`, fails upload, or RPC
/// transmission fails.
pub(crate) async fn upload_and_send_media(
    client: &Client,
    input_peer: tl::enums::InputPeer,
    topic: TopicId,
    file_path: &str,
    caption: Option<&str>,
    sound: SendSoundOverride,
    schedule_unix: Option<i64>,
) -> Result<MsgId, DomainError> {
    let path = Path::new(file_path.trim());
    let mut file = File::open(path)
        .await
        .map_err(|err| DomainError::from(MtprotoError::Io(err)))?;
    let total_len = file
        .seek(std::io::SeekFrom::End(0))
        .await
        .map_err(|err| DomainError::from(MtprotoError::Io(err)))?;
    file.seek(std::io::SeekFrom::Start(0))
        .await
        .map_err(|err| DomainError::from(MtprotoError::Io(err)))?;

    if total_len == 0 || total_len > MAX_UPLOAD_BYTES {
        return Err(DomainError::InvalidLength {
            field: "file_path",
            actual: usize::try_from(total_len).unwrap_or(usize::MAX),
            min: 1,
            max: usize::try_from(MAX_UPLOAD_BYTES).unwrap_or(usize::MAX),
        });
    }
    let size_usize = usize::try_from(total_len).map_err(|_| DomainError::Unsupported {
        reason: "file size exceeds addressable memory range",
    })?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("attachment.bin")
        .to_owned();

    let uploaded = client
        .upload_stream(&mut file, size_usize, file_name.clone())
        .await
        .map_err(|err| DomainError::from(MtprotoError::Io(err)))?;
    let media = build_uploaded_media(path, size_usize, uploaded.raw, file_name);
    send_uploaded_media_rpc(
        client,
        input_peer,
        topic,
        media,
        caption,
        sound,
        schedule_unix,
    )
    .await
}

fn build_uploaded_media(
    path: &Path,
    size_usize: usize,
    file: tl::enums::InputFile,
    file_name: String,
) -> tl::enums::InputMedia {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let send_as_photo = size_usize <= PHOTO_UPLOAD_THRESHOLD_BYTES
        && matches!(ext.as_deref(), Some("jpg" | "jpeg" | "png" | "webp"));

    if send_as_photo {
        tl::types::InputMediaUploadedPhoto {
            spoiler: false,
            file,
            stickers: None,
            ttl_seconds: None,
            live_photo: false,
            video: None,
        }
        .into()
    } else {
        tl::types::InputMediaUploadedDocument {
            nosound_video: false,
            force_file: false,
            spoiler: false,
            file,
            thumb: None,
            mime_type: infer_mime_type(ext.as_deref()),
            attributes: vec![tl::types::DocumentAttributeFilename { file_name }.into()],
            stickers: None,
            ttl_seconds: None,
            video_cover: None,
            video_timestamp: None,
        }
        .into()
    }
}

async fn send_uploaded_media_rpc(
    client: &Client,
    input_peer: tl::enums::InputPeer,
    topic: TopicId,
    media: tl::enums::InputMedia,
    caption: Option<&str>,
    sound: SendSoundOverride,
    schedule_unix: Option<i64>,
) -> Result<MsgId, DomainError> {
    let top_msg_id = (topic != TopicId::NONE).then_some(topic.get());
    let reply_to = top_msg_id.map(|top| {
        tl::types::InputReplyToMessage {
            reply_to_msg_id: top,
            top_msg_id: Some(top),
            reply_to_peer_id: None,
            quote_text: None,
            quote_entities: None,
            quote_offset: None,
            monoforum_peer_id: None,
            todo_item_id: None,
            poll_option: None,
            quote_rich: None,
        }
        .into()
    });
    let random_id = next_random_id();
    let req = tl::functions::messages::SendMedia {
        silent: matches!(sound, SendSoundOverride::ForceSilent),
        background: false,
        clear_draft: false,
        noforwards: false,
        update_stickersets_order: false,
        invert_media: false,
        allow_paid_floodskip: false,
        peer: input_peer,
        reply_to,
        media,
        message: caption.map_or("", str::trim).to_owned(),
        random_id,
        reply_markup: None,
        entities: None,
        schedule_date: schedule_unix.and_then(|ts| i32::try_from(ts).ok()),
        schedule_repeat_period: None,
        send_as: None,
        quick_reply_shortcut: None,
        effect: None,
        allow_paid_stars: None,
        suggested_post: None,
    };

    let updates = client
        .invoke(&req)
        .await
        .map_err(|err| DomainError::from(map_invocation_error(err)))?;
    extract_sent_msg_id(&updates, random_id).map_err(DomainError::from)
}

/// Downloads message media attachment for `full_id`, emitting progress increments over `progress`.
///
/// # Errors
///
/// Returns [`DomainError`] if the message or downloadable media is absent or transfer fails.
pub(crate) async fn download_message_media(
    client: &Client,
    input_peer: tl::enums::InputPeer,
    full_id: FullMsgId,
    progress: Option<flume::Sender<TransportTransferProgress>>,
) -> Result<MediaDownloadOutput, DomainError> {
    let raw_id = i32::try_from(full_id.msg.get()).map_err(|_| DomainError::InvalidId {
        kind: "message",
        value: full_id.msg.get(),
    })?;
    let input_msg = vec![tl::enums::InputMessage::Id(tl::types::InputMessageId {
        id: raw_id,
    })];
    let res = if full_id.peer.kind() == PeerKind::ChannelOrSupergroup {
        let channel = input_peer_to_channel(input_peer).map_err(DomainError::from)?;
        client
            .invoke(&tl::functions::channels::GetMessages {
                channel,
                id: input_msg,
            })
            .await
    } else {
        client
            .invoke(&tl::functions::messages::GetMessages { id: input_msg })
            .await
    }
    .map_err(|err| DomainError::from(map_invocation_error(err)))?;

    let messages = match res {
        tl::enums::messages::Messages::Messages(m) => m.messages,
        tl::enums::messages::Messages::Slice(m) => m.messages,
        tl::enums::messages::Messages::ChannelMessages(m) => m.messages,
        tl::enums::messages::Messages::NotModified(_) => Vec::new(),
    };

    let msg_obj = messages
        .into_iter()
        .find_map(|m| match m {
            tl::enums::Message::Message(inner) if inner.id == raw_id => Some(inner),
            _ => None,
        })
        .ok_or(DomainError::Unsupported {
            reason: "target message not found for media download",
        })?;

    let meta = extract_media_meta(&msg_obj);
    let raw_media = msg_obj.media.ok_or(DomainError::Unsupported {
        reason: "message contains no media attachment",
    })?;

    if let tl::enums::MessageMedia::WebPage(wp) = &raw_media {
        return download_webpage_preview(client, full_id, wp, progress).await;
    }

    let downloadable = Media::from_raw(raw_media).ok_or(DomainError::Unsupported {
        reason: "attachment type does not expose a downloadable file stream",
    })?;

    if progress.is_none()
        && let Some(preview) =
            download_inline_raster_preview(client, full_id, &downloadable, meta.as_ref()).await?
    {
        return Ok(preview);
    }

    let expected_total = downloadable
        .size()
        .and_then(|s| u64::try_from(s).ok())
        .or_else(|| meta.as_ref().and_then(|m| m.size_bytes));
    let buffer =
        stream_downloadable(client, &downloadable, full_id, expected_total, progress).await?;

    Ok(MediaDownloadOutput {
        id: full_id,
        bytes: Bytes::from(buffer),
        file_name: meta.as_ref().and_then(|m| m.file_name.clone()),
        mime_type: meta.and_then(|m| m.mime_type),
    })
}

async fn download_webpage_preview(
    client: &Client,
    full_id: FullMsgId,
    wp: &tl::types::MessageMediaWebPage,
    progress: Option<flume::Sender<TransportTransferProgress>>,
) -> Result<MediaDownloadOutput, DomainError> {
    let tl::enums::WebPage::Page(page) = &wp.webpage else {
        return Err(DomainError::Unsupported {
            reason: "webpage preview has no downloadable photo",
        });
    };
    let Some(tl::enums::Photo::Photo(photo)) = &page.photo else {
        return Err(DomainError::Unsupported {
            reason: "webpage preview photo is missing",
        });
    };
    let wrapped = tl::enums::MessageMedia::Photo(tl::types::MessageMediaPhoto {
        spoiler: false,
        photo: Some(tl::enums::Photo::Photo(photo.clone())),
        ttl_seconds: None,
        live_photo: false,
        video: None,
    });
    let downloadable = Media::from_raw(wrapped).ok_or(DomainError::Unsupported {
        reason: "webpage photo not downloadable",
    })?;
    let expected = downloadable.size().and_then(|s| u64::try_from(s).ok());
    let buf = stream_downloadable(client, &downloadable, full_id, expected, progress).await?;
    Ok(MediaDownloadOutput {
        id: full_id,
        bytes: Bytes::from(buf),
        file_name: None,
        mime_type: Some(CompactString::const_new("image/jpeg")),
    })
}

async fn download_inline_raster_preview(
    client: &Client,
    full_id: FullMsgId,
    media: &Media,
    meta: Option<&MediaMeta>,
) -> Result<Option<MediaDownloadOutput>, DomainError> {
    match media {
        Media::Photo(photo) => {
            let thumbs = photo.thumbs();
            if let Some(best) = select_best_raster_thumb(&thumbs) {
                let target = PhotoThumbTarget {
                    thumb: best,
                    dc_id: photo.dc_id(),
                };
                if let Ok(bytes) = stream_downloadable(client, &target, full_id, None, None).await
                    && !bytes.is_empty()
                {
                    return Ok(Some(MediaDownloadOutput {
                        id: full_id,
                        bytes: Bytes::from(bytes),
                        file_name: meta.and_then(|m| m.file_name.clone()),
                        mime_type: Some(CompactString::const_new("image/jpeg")),
                    }));
                }
            }
            if let Some(inline) = meta.and_then(|m| m.thumbnail_bytes.clone()) {
                return Ok(Some(MediaDownloadOutput {
                    id: full_id,
                    bytes: inline,
                    file_name: meta.and_then(|m| m.file_name.clone()),
                    mime_type: Some(CompactString::const_new("image/jpeg")),
                }));
            }
            Ok(None)
        }
        Media::Sticker(sticker) => {
            let mime = sticker.document.mime_type().unwrap_or("");
            if mime.starts_with("image/") {
                return Ok(None);
            }
            download_document_thumb_output(client, full_id, &sticker.document, meta).await
        }
        Media::Document(doc) => {
            let mime = doc.mime_type().unwrap_or("");
            if mime.starts_with("image/") {
                return Ok(None);
            }
            download_document_thumb_output(client, full_id, doc, meta).await
        }
        _ => Ok(None),
    }
}

async fn download_document_thumb_output(
    client: &Client,
    full_id: FullMsgId,
    doc: &grammers_client::media::Document,
    meta: Option<&MediaMeta>,
) -> Result<Option<MediaDownloadOutput>, DomainError> {
    let thumbs = doc.thumbs();
    if let Some(best) = select_best_raster_thumb(&thumbs) {
        let target = PhotoThumbTarget {
            thumb: best,
            dc_id: doc.dc_id(),
        };
        if let Ok(bytes) = stream_downloadable(client, &target, full_id, None, None).await
            && !bytes.is_empty()
        {
            return Ok(Some(MediaDownloadOutput {
                id: full_id,
                bytes: Bytes::from(bytes),
                file_name: meta.and_then(|m| m.file_name.clone()),
                mime_type: Some(CompactString::const_new("image/jpeg")),
            }));
        }
    }
    Ok(meta.and_then(|m| {
        m.thumbnail_bytes.clone().map(|bytes| MediaDownloadOutput {
            id: full_id,
            bytes,
            file_name: m.file_name.clone(),
            mime_type: Some(CompactString::const_new("image/jpeg")),
        })
    }))
}

fn select_best_raster_thumb(thumbs: &[PhotoSize]) -> Option<PhotoSize> {
    let best_remote = thumbs
        .iter()
        .filter(|t| matches!(t, PhotoSize::Size(_) | PhotoSize::Progressive(_)))
        .max_by_key(|t| t.size())
        .cloned();
    best_remote.or_else(|| {
        thumbs
            .iter()
            .find(|t| matches!(t, PhotoSize::Cached(_) | PhotoSize::Stripped(_)))
            .cloned()
    })
}

async fn stream_downloadable<D: Downloadable>(
    client: &Client,
    downloadable: &D,
    full_id: FullMsgId,
    expected_total: Option<u64>,
    progress: Option<flume::Sender<TransportTransferProgress>>,
) -> Result<Vec<u8>, DomainError> {
    let prealloc = expected_total
        .and_then(|s| usize::try_from(s).ok())
        .map_or(0, |s| s.min(16 * 1024 * 1024));
    let mut buffer = Vec::with_capacity(prealloc);
    let mut iter = client.iter_download(downloadable);
    while let Some(chunk) = iter
        .next()
        .await
        .map_err(|err| DomainError::from(map_invocation_error(err)))?
    {
        if buffer.len().saturating_add(chunk.len()) > MAX_INMEMORY_MEDIA_BYTES {
            return Err(DomainError::Unsupported {
                reason: "media exceeds 256 MiB in-memory download cap",
            });
        }
        buffer.extend_from_slice(&chunk);
        if let Some(tx) = &progress {
            let _ = tx.try_send(TransportTransferProgress {
                id: full_id,
                bytes_done: u64::try_from(buffer.len()).unwrap_or(u64::MAX),
                bytes_total: expected_total,
            });
        }
    }
    Ok(buffer)
}

struct PhotoThumbTarget {
    thumb: PhotoSize,
    dc_id: Option<i32>,
}

impl Downloadable for PhotoThumbTarget {
    fn to_raw_input_location(&self) -> Option<tl::enums::InputFileLocation> {
        self.thumb.to_raw_input_location()
    }

    fn to_data(&self) -> Option<Vec<u8>> {
        self.thumb.to_data()
    }

    fn size(&self) -> Option<usize> {
        Some(self.thumb.size()).filter(|&s| s > 0)
    }

    fn dc_id(&self) -> Option<i32> {
        self.dc_id
    }
}

struct AvatarPhotoTarget {
    location: tl::enums::InputFileLocation,
    dc_id: i32,
}

impl Downloadable for AvatarPhotoTarget {
    fn to_raw_input_location(&self) -> Option<tl::enums::InputFileLocation> {
        Some(self.location.clone())
    }

    fn dc_id(&self) -> Option<i32> {
        Some(self.dc_id)
    }
}

struct AvatarPhotoMeta {
    photo_id: i64,
    dc_id: i32,
    stripped_thumb: Option<Vec<u8>>,
}

/// Fetches a compact peer avatar photo (`Option<Bytes>`) when present.
///
/// # Errors
///
/// Returns [`DomainError`] on RPC or file download failure.
pub(crate) async fn fetch_peer_avatar_bytes(
    client: &Client,
    peer: PeerId,
    input_peer: tl::enums::InputPeer,
) -> Result<Option<Bytes>, DomainError> {
    let avatar_meta = match &input_peer {
        tl::enums::InputPeer::User(u) => {
            let users = client
                .invoke(&tl::functions::users::GetUsers {
                    id: vec![tl::enums::InputUser::User(tl::types::InputUser {
                        user_id: u.user_id,
                        access_hash: u.access_hash,
                    })],
                })
                .await
                .map_err(|err| DomainError::from(map_invocation_error(err)))?;
            extract_user_avatar_meta(users)
        }
        tl::enums::InputPeer::PeerSelf => {
            let users = client
                .invoke(&tl::functions::users::GetUsers {
                    id: vec![tl::enums::InputUser::UserSelf],
                })
                .await
                .map_err(|err| DomainError::from(map_invocation_error(err)))?;
            extract_user_avatar_meta(users)
        }
        tl::enums::InputPeer::Chat(c) => {
            let res = client
                .invoke(&tl::functions::messages::GetChats {
                    id: vec![c.chat_id],
                })
                .await
                .map_err(|err| DomainError::from(map_invocation_error(err)))?;
            extract_chat_avatar_meta(res)
        }
        tl::enums::InputPeer::Channel(ch) => {
            let res = client
                .invoke(&tl::functions::channels::GetChannels {
                    id: vec![tl::enums::InputChannel::Channel(tl::types::InputChannel {
                        channel_id: ch.channel_id,
                        access_hash: ch.access_hash,
                    })],
                })
                .await
                .map_err(|err| DomainError::from(map_invocation_error(err)))?;
            extract_chat_avatar_meta(res)
        }
        _ => None,
    };

    let _ = tl_peer_to_domain(&tl::enums::Peer::User(tl::types::PeerUser {
        user_id: peer.get().abs().max(1),
    }));

    let Some(meta) = avatar_meta else {
        return Ok(None);
    };

    let target = AvatarPhotoTarget {
        location: tl::enums::InputFileLocation::InputPeerPhotoFileLocation(
            tl::types::InputPeerPhotoFileLocation {
                big: false,
                peer: input_peer,
                photo_id: meta.photo_id,
            },
        ),
        dc_id: meta.dc_id,
    };
    let mut out = Vec::with_capacity(16 * 1024);
    let mut iter = client.iter_download(&target);
    while let Ok(Some(chunk)) = iter.next().await {
        if out.len().saturating_add(chunk.len()) > MAX_AVATAR_BYTES {
            break;
        }
        out.extend_from_slice(&chunk);
    }
    if !out.is_empty() {
        return Ok(Some(Bytes::from(out)));
    }
    Ok(meta
        .stripped_thumb
        .as_deref()
        .and_then(expand_stripped_jpeg))
}

fn extract_user_avatar_meta(users: Vec<tl::enums::User>) -> Option<AvatarPhotoMeta> {
    users.into_iter().find_map(|u| match u {
        tl::enums::User::User(user) => match user.photo {
            Some(tl::enums::UserProfilePhoto::Photo(p)) => Some(AvatarPhotoMeta {
                photo_id: p.photo_id,
                dc_id: p.dc_id,
                stripped_thumb: p.stripped_thumb,
            }),
            _ => None,
        },
        tl::enums::User::Empty(_) => None,
    })
}

fn extract_chat_avatar_meta(res: tl::enums::messages::Chats) -> Option<AvatarPhotoMeta> {
    let chats = match res {
        tl::enums::messages::Chats::Chats(c) => c.chats,
        tl::enums::messages::Chats::Slice(c) => c.chats,
    };
    chats.into_iter().find_map(|chat| match chat {
        tl::enums::Chat::Chat(c) => match c.photo {
            tl::enums::ChatPhoto::Photo(p) => Some(AvatarPhotoMeta {
                photo_id: p.photo_id,
                dc_id: p.dc_id,
                stripped_thumb: p.stripped_thumb,
            }),
            tl::enums::ChatPhoto::Empty => None,
        },
        tl::enums::Chat::Channel(ch) => match ch.photo {
            tl::enums::ChatPhoto::Photo(p) => Some(AvatarPhotoMeta {
                photo_id: p.photo_id,
                dc_id: p.dc_id,
                stripped_thumb: p.stripped_thumb,
            }),
            tl::enums::ChatPhoto::Empty => None,
        },
        _ => None,
    })
}

/// Expands Telegram's `PhotoStrippedSize` (`[0x01, h_div8, w_div8, ...entropy]`) into valid JPEG.
pub(crate) fn expand_stripped_jpeg(raw: &[u8]) -> Option<Bytes> {
    if raw.len() < 3 || raw[0] != 0x01 {
        return None;
    }
    let dummy_photo = tl::types::Photo {
        has_stickers: false,
        id: 0,
        access_hash: 0,
        file_reference: Vec::new(),
        date: 0,
        sizes: vec![tl::enums::PhotoSize::PhotoStrippedSize(
            tl::types::PhotoStrippedSize {
                r#type: "i".to_owned(),
                bytes: raw.to_vec(),
            },
        )],
        video_sizes: None,
        dc_id: 2,
    };
    let size = grammers_client::media::Photo::from_raw(tl::enums::Photo::Photo(dummy_photo))
        .thumbs()
        .into_iter()
        .next()?;
    let data = size.to_data()?;
    (!data.is_empty()).then(|| Bytes::from(data))
}

fn infer_mime_type(ext: Option<&str>) -> String {
    match ext {
        Some("png") => "image/png".to_owned(),
        Some("jpg" | "jpeg") => "image/jpeg".to_owned(),
        Some("webp") => "image/webp".to_owned(),
        Some("gif") => "image/gif".to_owned(),
        Some("mp4") => "video/mp4".to_owned(),
        Some("webm") => "video/webm".to_owned(),
        Some("mp3") => "audio/mpeg".to_owned(),
        Some("ogg" | "opus") => "audio/ogg".to_owned(),
        Some("pdf") => "application/pdf".to_owned(),
        Some("txt" | "md" | "log") => "text/plain".to_owned(),
        _ => "application/octet-stream".to_owned(),
    }
}
