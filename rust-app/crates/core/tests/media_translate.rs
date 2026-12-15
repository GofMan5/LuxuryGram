#![forbid(unsafe_code)]
//! Integration tests for `MessageShot` PNG export, `MultiTranslator` 500-entry LRU,
//! `FunStatClient` gating/TTL cache, `RodioSymphoniaAudio`, and `AdaptivePaletteQuantizer`.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use compact_str::CompactString;
use image::{Rgba, RgbaImage};
use luxurygram_core::{
    AdaptivePaletteQuantizer, CacheMode, FunStatClient, FunStatEndpoint, MAX_FUNSTAT_CACHE_ENTRIES,
    MAX_TRANSLATION_CACHE, MessageShotConfig, MessageShotFlags, MessageShotItem, MultiTranslator,
    NativeTranslateDelegate, PlaybackCompletion, PlaybackPositionStore, RodioSymphoniaAudio,
    TelegramTranslateDelegate, TranslatorEndpoints, decode_audio_bytes, render_message_shot_png,
    render_message_shot_rgba, should_remember_playback_position,
};
use luxurygram_design_tokens::ThemePreset;
use luxurygram_domain::{
    AudioEnginePort, BoxFuture, ClockPort, DomainError, EntityKind, EntitySpan, FullMsgId, MsgId,
    PeerId, ToggleState, TranslatorPort, TranslatorProvider,
};
use smallvec::SmallVec;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn peer(raw: i64) -> PeerId {
    PeerId::try_new(raw).unwrap_or_else(|e| panic!("valid peer id {raw}: {e}"))
}

fn msg(raw: i64) -> MsgId {
    MsgId::try_new(raw).unwrap_or_else(|e| panic!("valid msg id {raw}: {e}"))
}

fn unwrap_ok<T, E: core::fmt::Display>(res: Result<T, E>, context: &str) -> T {
    match res {
        Ok(val) => val,
        Err(err) => panic!("{context}: {err}"),
    }
}

fn run_async<F, T>(fut: F) -> T
where
    F: Future<Output = T>,
{
    let rt = unwrap_ok(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build(),
        "build tokio rt",
    );
    rt.block_on(fut)
}

#[test]
fn message_shot_png_renders_themes_anonymization_and_spoilers() {
    let mut entities = SmallVec::new();
    entities.push(EntitySpan {
        start: 0,
        end: 6,
        kind: EntityKind::Spoiler,
        payload: None,
    });
    let items = vec![
        MessageShotItem {
            sender: peer(101),
            sender_name: CompactString::from("Alice"),
            is_outgoing: false,
            text: "Secret message".to_owned(),
            entities,
            reply_preview: None,
            reactions: SmallVec::new(),
            date_label: CompactString::from("2026-12-14"),
            time_label: CompactString::from("12:00"),
        },
        MessageShotItem {
            sender: peer(202),
            sender_name: CompactString::from("Bob"),
            is_outgoing: true,
            text: "Reply".to_owned(),
            entities: SmallVec::new(),
            reply_preview: Some(CompactString::from("Secret")),
            reactions: SmallVec::new(),
            date_label: CompactString::from("2026-12-14"),
            time_label: CompactString::from("12:01"),
        },
        MessageShotItem {
            sender: peer(101),
            sender_name: CompactString::from("Alice"),
            is_outgoing: false,
            text: "Followup".to_owned(),
            entities: SmallVec::new(),
            reply_preview: None,
            reactions: SmallVec::new(),
            date_label: CompactString::from("2026-12-14"),
            time_label: CompactString::from("12:02"),
        },
    ];

    let dark_cfg = MessageShotConfig {
        flags: MessageShotFlags::BACKGROUND
            | MessageShotFlags::ANONYMOUS
            | MessageShotFlags::REVEAL_SPOILERS,
        theme: ThemePreset::ObsidianGold,
        width_px: 520,
    };
    let dark_png = unwrap_ok(render_message_shot_png(&items, dark_cfg), "render dark PNG");
    assert!(
        dark_png.starts_with(b"\x89PNG\r\n\x1a\n"),
        "valid PNG signature"
    );

    let dark_rgba = unwrap_ok(
        render_message_shot_rgba(&items, dark_cfg),
        "render dark RGBA",
    );
    assert_eq!(
        dark_rgba.resolved_senders,
        vec![
            CompactString::from("User 1"),
            CompactString::from("User 2"),
            CompactString::from("User 1")
        ],
        "anonymous labels deterministic"
    );

    let light_rgba = unwrap_ok(
        render_message_shot_rgba(
            &items,
            MessageShotConfig {
                theme: ThemePreset::Daylight,
                ..dark_cfg
            },
        ),
        "render Daylight RGBA",
    );
    assert_ne!(
        dark_rgba.image.get_pixel(2, 2),
        light_rgba.image.get_pixel(2, 2),
        "dark vs light bg differs"
    );

    let masked_rgba = unwrap_ok(
        render_message_shot_rgba(
            &items,
            MessageShotConfig {
                flags: MessageShotFlags::BACKGROUND | MessageShotFlags::ANONYMOUS,
                ..dark_cfg
            },
        ),
        "render masked spoiler RGBA",
    );
    assert_ne!(
        dark_rgba.image.as_raw(),
        masked_rgba.image.as_raw(),
        "REVEAL_SPOILERS changes pixels"
    );
}

struct StubTelegramTranslator;
impl TelegramTranslateDelegate for StubTelegramTranslator {
    fn translate_telegram<'a>(
        &'a self,
        lang: &'a str,
        text: &'a str,
    ) -> BoxFuture<'a, Result<String, DomainError>> {
        Box::pin(async move { Ok(format!("tg:{lang}:{text}")) })
    }
}

struct StubNativeTranslator;
impl NativeTranslateDelegate for StubNativeTranslator {
    fn translate_native<'a>(
        &'a self,
        lang: &'a str,
        text: &'a str,
    ) -> BoxFuture<'a, Result<String, DomainError>> {
        Box::pin(async move { Ok(format!("native:{lang}:{text}")) })
    }
}

async fn spawn_http_mock(
    hits: Arc<AtomicUsize>,
    body: &'static str,
) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = unwrap_ok(
        TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await,
        "bind mock",
    );
    let addr = unwrap_ok(listener.local_addr(), "mock addr");
    let handle = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            hits.fetch_add(1, Ordering::SeqCst);
            let mut req_buf = [0_u8; 2048];
            let _ = sock.read(&mut req_buf).await;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });
    (addr, handle)
}

#[test]
fn translator_providers_and_500_lru_cache_avoid_duplicate_http_hits() {
    run_async(async {
        let g_hits = Arc::new(AtomicUsize::new(0));
        let (g_addr, g_task) = spawn_http_mock(Arc::clone(&g_hits), r#"["Hola mundo"]"#).await;
        let y_hits = Arc::new(AtomicUsize::new(0));
        let (y_addr, y_task) =
            spawn_http_mock(Arc::clone(&y_hits), r#"{"text":["Bonjour le monde"]}"#).await;

        let translator = MultiTranslator::new(TranslatorEndpoints {
            google_url: format!("http://{g_addr}/translateHtml"),
            yandex_url: format!("http://{y_addr}/tr.json/translate"),
        })
        .with_telegram_delegate(Arc::new(StubTelegramTranslator))
        .with_native_delegate(Arc::new(StubNativeTranslator));

        let g1 = unwrap_ok(
            translator
                .translate(TranslatorProvider::Google, "es", "Hello world")
                .await,
            "Google 1",
        );
        let g2 = unwrap_ok(
            translator
                .translate(TranslatorProvider::Google, "es", "Hello world")
                .await,
            "Google 2",
        );
        assert_eq!(g1, "Hola mundo", "Google decoded");
        assert_eq!(g2, "Hola mundo", "Google cached");
        assert_eq!(
            g_hits.load(Ordering::SeqCst),
            1,
            "500-LRU skips duplicate HTTP"
        );

        let y1 = unwrap_ok(
            translator
                .translate(TranslatorProvider::Yandex, "fr", "Hello world")
                .await,
            "Yandex",
        );
        assert_eq!(y1, "Bonjour le monde", "Yandex decoded");
        let tg = unwrap_ok(
            translator
                .translate(TranslatorProvider::Telegram, "de", "Hi")
                .await,
            "Telegram",
        );
        let nat = unwrap_ok(
            translator
                .translate(TranslatorProvider::Native, "de", "Hi")
                .await,
            "Native",
        );
        assert_eq!(tg, "tg:de:Hi", "Telegram delegate");
        assert_eq!(nat, "native:de:Hi", "Native delegate");
        assert_eq!(MAX_TRANSLATION_CACHE, 500, "500-LRU constant");

        g_task.abort();
        y_task.abort();
    });
}

struct FixedClock(i64);
impl ClockPort for FixedClock {
    fn now_unix_secs(&self) -> i64 {
        self.0
    }
    fn monotonic_nanos(&self) -> u64 {
        0
    }
}

#[test]
fn funstat_gating_ttl_cache_jwt_invalidation_and_persistence() {
    run_async(async {
        let hits = Arc::new(AtomicUsize::new(0));
        let (addr, task) = spawn_http_mock(
            Arc::clone(&hits),
            r#"{"success":true,"current_balance":42.5,"request_cost":0.0,"reputation":"clean"}"#,
        )
        .await;

        let client = FunStatClient::new();
        let clock = FixedClock(1_765_000_000);
        let endpoint = FunStatEndpoint::UserReputation { user_id: 123_456 };
        assert!(
            client
                .fetch(&endpoint, CacheMode::PreferCache, &clock)
                .await
                .is_err(),
            "gated when disabled"
        );

        let base = format!("http://{addr}");
        client.configure(ToggleState::Enabled, "jwt.token.one", &base);
        let first = unwrap_ok(
            client
                .fetch(&endpoint, CacheMode::PreferCache, &clock)
                .await,
            "FunStat fetch",
        );
        assert!(
            !first.from_cache && first.current_balance == Some(42.5),
            "live fetch succeeds"
        );
        let cached = unwrap_ok(
            client
                .fetch(&endpoint, CacheMode::PreferCache, &clock)
                .await,
            "FunStat cache",
        );
        assert!(
            cached.from_cache && hits.load(Ordering::SeqCst) == 1,
            "1h TTL cache serves without HTTP"
        );

        let exported = unwrap_ok(
            client.export_cache_json(clock.now_unix_secs() * 1000),
            "export cache",
        );
        client.configure(ToggleState::Enabled, "jwt.token.two", &base);
        assert_eq!(client.cache_len(), 0, "JWT change clears cache");
        let rejected = unwrap_ok(
            client.load_cache_json(&exported, clock.now_unix_secs() * 1000),
            "load old JWT",
        );
        assert_eq!(rejected, 0, "mismatched JWT cache discarded");
        assert_eq!(MAX_FUNSTAT_CACHE_ENTRIES, 512, "FunStat cache cap 512");

        task.abort();
    });
}

fn synth_mono_pcm_wav(sample_rate: u32, duration_secs: u32) -> Vec<u8> {
    let total_samples = sample_rate * duration_secs;
    let data_bytes = total_samples * 2;
    let mut out = Vec::with_capacity(usize::try_from(44 + data_bytes).unwrap_or(44));
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for ix in 0..total_samples {
        let sample = if (ix / 40) % 2 == 0 {
            8_000_i16
        } else {
            -8_000_i16
        };
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

#[test]
fn audio_wav_decode_remember_positions_and_adaptive_palette() {
    let wav = synth_mono_pcm_wav(16_000, 1);
    let decoded = unwrap_ok(decode_audio_bytes(&wav), "decode WAV");
    assert_eq!(decoded.info.sample_rate, 16_000, "sample_rate");
    assert_eq!(decoded.info.channels, 1, "channels");
    assert_eq!(decoded.info.duration_secs, 1, "duration_secs");
    assert_eq!(decoded.samples.len(), 16_000, "samples len");

    assert!(
        !should_remember_playback_position(300, ToggleState::Disabled),
        "<20m disabled"
    );
    assert!(
        should_remember_playback_position(1_200, ToggleState::Disabled),
        ">=20m always remembered"
    );
    assert!(
        should_remember_playback_position(45, ToggleState::Enabled),
        "remember_all_positions works"
    );

    let track_id = FullMsgId::new(peer(77), msg(88));
    let mut store = PlaybackPositionStore::default();
    store.record_position(
        track_id,
        19,
        45,
        ToggleState::Enabled,
        PlaybackCompletion::InProgress,
    );
    assert_eq!(store.saved_position(track_id), 19, "saved position");
    store.record_position(
        track_id,
        45,
        45,
        ToggleState::Enabled,
        PlaybackCompletion::Finished,
    );
    assert_eq!(
        store.saved_position(track_id),
        0,
        "finished clears position"
    );

    let engine = RodioSymphoniaAudio::new(ToggleState::Enabled);
    run_async(async {
        unwrap_ok(
            engine
                .play_audio(track_id, bytes::Bytes::from(wav), 0)
                .await,
            "play_audio",
        );
        unwrap_ok(engine.set_paused(ToggleState::Enabled).await, "pause");
        unwrap_ok(engine.stop().await, "stop");
    });

    let mut img = RgbaImage::new(32, 32);
    for y in 0..32_u32 {
        for x in 0..32_u32 {
            let px = if x < 8 {
                Rgba([0, 0, 0, 255])
            } else if x < 16 {
                Rgba([255, 255, 255, 255])
            } else if y < 16 {
                Rgba([22, 180, 95, 255])
            } else {
                Rgba([115, 130, 145, 255])
            };
            img.put_pixel(x, y, px);
        }
    }
    let palette = AdaptivePaletteQuantizer::default().from_rgba(&img);
    assert!(
        palette.dominant.is_some() && !palette.swatches.is_empty(),
        "swatches extracted"
    );
    for swatch in &palette.swatches {
        assert!(
            swatch.hsl[2] > 0.05 && swatch.hsl[2] < 0.95,
            "black/white filtered"
        );
    }
    assert!(
        palette.vibrant.is_some() || palette.muted.is_some(),
        "vibrant/muted scored"
    );
}
