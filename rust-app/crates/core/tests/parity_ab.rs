#![forbid(unsafe_code)]
//! Deterministic seeded A/B differential parity suite (`N >= 5` seeds) comparing
//! production Rust implementations against independent clean-room reference specs across
//! `zxcvbn-translit`, `apply_grouping_columns`, `fold_rekey_anchor`, `strip_tracking_params`,
//! `is_unsafe_external_url`, and Ghost Mode scheduling + exclusions.

use luxurygram_core::{
    GHOST_BASE_SCHEDULE_DELAY_SECS, GhostEngine, GhostScheduleInput, GhostScheduleKind,
    GhostScopeMode, ProxyPresence, evaluate_passcode_strength,
};
use luxurygram_domain::{
    ATTACH_SECONDS, AccountId, FullMsgId, GhostConfig, GhostFlags, GhostProfile, GhostReadBehavior,
    GhostSendWithoutSound, MsgFlags, MsgId, PeerId, apply_grouping_columns, fold_rekey_anchor,
    is_unsafe_external_url, strip_tracking_params,
};
use luxurygram_zxcvbn_translit::{map_word, transform};

const SEEDS: [u64; 6] = [
    0x1111_2222_3333_4444,
    0xDEAD_BEEF_CAFE_BABE,
    0x9E37_79B9_7F4A_7C15,
    0x0123_4567_89AB_CDEF,
    0xA5A5_5A5A_F0F0_0F0F,
    0xFFFF_0000_1357_2468,
];

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        usize::try_from(self.next_u64() % u64::try_from(bound.max(1)).unwrap_or(1)).unwrap_or(0)
    }
}

fn ref_translit_char(ch: char) -> Option<&'static str> {
    let lower = match ch {
        '\u{0400}'..='\u{040F}' => char::from_u32(u32::from(ch) + 0x50).unwrap_or(ch),
        '\u{0410}'..='\u{042F}' => char::from_u32(u32::from(ch) + 0x20).unwrap_or(ch),
        '\u{0490}' => '\u{0491}',
        _ => ch,
    };
    let table: [(char, &str); 49] = [
        ('а', "a"),
        ('б', "b"),
        ('в', "v"),
        ('г', "g"),
        ('д', "d"),
        ('е', "e"),
        ('ж', "zh"),
        ('з', "z"),
        ('и', "i"),
        ('й', "y"),
        ('к', "k"),
        ('л', "l"),
        ('м', "m"),
        ('н', "n"),
        ('о', "o"),
        ('п', "p"),
        ('р', "r"),
        ('с', "s"),
        ('т', "t"),
        ('у', "u"),
        ('ф', "f"),
        ('х', "kh"),
        ('ц', "ts"),
        ('ч', "ch"),
        ('ш', "sh"),
        ('щ', "sch"),
        ('ъ', ""),
        ('ы', "y"),
        ('ь', ""),
        ('э', "e"),
        ('ю', "yu"),
        ('я', "ya"),
        ('ѐ', "e"),
        ('ё', "yo"),
        ('ђ', "dj"),
        ('ѓ', "g"),
        ('є', "ye"),
        ('ѕ', "dz"),
        ('і', "i"),
        ('ї', "yi"),
        ('ј', "j"),
        ('љ', "lj"),
        ('њ', "nj"),
        ('ћ', "c"),
        ('ќ', "k"),
        ('ѝ', "i"),
        ('ў', "w"),
        ('џ', "dz"),
        ('ґ', "g"),
    ];
    table
        .iter()
        .find_map(|&(c, lat)| (c == lower).then_some(lat))
}

fn ref_map_word(bytes: &[u8]) -> Option<String> {
    let s = core::str::from_utf8(bytes).ok()?;
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii() {
            out.push(ch);
        } else {
            out.push_str(ref_translit_char(ch)?);
        }
    }
    (out.len() >= 2).then_some(out)
}

fn ref_transform(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut first_line = true;
    for line in input.split(|&b| b == b'\n') {
        if line.is_empty() && first_line && input.ends_with(b"\n") {
            first_line = false;
            continue;
        }
        first_line = false;
        let clean = line.strip_suffix(b"\r").unwrap_or(line);
        let token = clean.split(u8::is_ascii_whitespace).next().unwrap_or(b"");
        if let Some(mapped) = ref_map_word(token)
            && !matches!(mapped.as_str(), "chffffff" | "fntahoma" | "b1" | "i0")
        {
            out.extend_from_slice(mapped.as_bytes());
            out.push(b'\n');
        }
    }
    out
}

#[test]
fn parity_ab_zxcvbn_translit_across_six_seeds() {
    let tokens: [&[u8]; 10] = [
        b"\xd0\x9f\xd0\xb0\xd1\x80\xd0\xbe\xd0\xbb\xd1\x8c",
        b"\xd0\x99\xd1\x86\xd1\x83\xd0\xba\xd0\xb5\xd0\xbd123",
        b"\xd0\x81\xd0\xb6\xd0\xb8\xd0\xba_\xd1\x8a\xd1\x8c",
        b"\xd0\x90",
        b"chffffff",
        b"fntahoma",
        b"\xff\xfe\xfd",
        b"qwerty",
        b"\xd0\x9f\xd1\x80\xd0\xb8\xd0\xb2\xd0\xb5\xd1\x82\xd0\x8e\xd0\x91",
        b"\xd2\x90\xd0\xb0\xd0\xb7\xd0\xb0",
    ];
    for &seed in &SEEDS {
        let mut rng = SplitMix64(seed);
        let mut dict_buf = Vec::new();
        for _ in 0..32 {
            let word = tokens[rng.next_usize(tokens.len())];
            assert_eq!(
                map_word(word),
                ref_map_word(word),
                "map_word parity failed on seed {seed:#x}"
            );
            dict_buf.extend_from_slice(word);
            if rng.next_usize(3) == 0 {
                dict_buf.extend_from_slice(b" extra\r\n");
            } else {
                dict_buf.push(b'\n');
            }
        }
        assert_eq!(
            transform(&dict_buf).expect("non-empty dictionary maps"),
            ref_transform(&dict_buf),
            "transform parity failed on seed {seed:#x}"
        );
        let feedback = evaluate_passcode_strength("йцукен99");
        assert!(
            feedback.dictionary_matched,
            "transliterated dictionary must match"
        );
    }
}

#[test]
fn parity_ab_grouping_and_rekey_anchor_across_six_seeds() {
    let p_chat = PeerId::try_new(-1_001_222_333_444).expect("valid peer");
    for &seed in &SEEDS {
        let mut rng = SplitMix64(seed);
        let count = 120_usize;
        let mut ts = 1_765_000_000_i64;
        let mut dates = Vec::with_capacity(count);
        let mut senders = Vec::with_capacity(count);
        let mut flags = Vec::with_capacity(count);
        let offsets = [-18_000_i32, 0, 10_800, 32_400];
        let utc_off = offsets[rng.next_usize(offsets.len())];

        for _ in 0..count {
            let step = match rng.next_usize(5) {
                0 => 0,
                1 => 899,
                2 => 900,
                3 => 901,
                _ => 45_000,
            };
            ts = ts.saturating_add(step);
            dates.push(ts);
            senders.push(u32::try_from(rng.next_usize(3)).unwrap_or(0));
            flags.push(if rng.next_usize(10) == 0 {
                MsgFlags::SERVICE
            } else {
                MsgFlags::empty()
            });
        }

        let mut got_days = vec![false; count];
        let mut got_first = vec![false; count];
        apply_grouping_columns(
            &dates,
            &senders,
            &flags,
            &mut got_days,
            &mut got_first,
            utc_off,
        );

        let (mut prev_day, mut prev_sender, mut prev_ts, mut prev_srv) = (None, None, 0_i64, false);
        for ix in 0..count {
            let day = dates[ix]
                .saturating_add(i64::from(utc_off))
                .div_euclid(86_400);
            let is_srv = flags[ix].contains(MsgFlags::SERVICE);
            let exp_new_day = prev_day != Some(day);
            let exp_attach = !is_srv
                && !prev_srv
                && !exp_new_day
                && prev_sender == Some(senders[ix])
                && dates[ix] >= prev_ts
                && dates[ix] - prev_ts <= ATTACH_SECONDS;
            assert_eq!(
                got_days[ix], exp_new_day,
                "day header parity failed at {ix} seed {seed:#x}"
            );
            assert_eq!(
                got_first[ix], !exp_attach,
                "group parity failed at {ix} seed {seed:#x}"
            );
            prev_day = Some(day);
            prev_sender = Some(senders[ix]);
            prev_ts = dates[ix];
            prev_srv = is_srv;
        }

        let mut rekeys = Vec::with_capacity(24);
        for _ in 0..24 {
            let old = FullMsgId::new(
                p_chat,
                MsgId::try_new(-i64::try_from(rng.next_usize(12) + 1).unwrap_or(1)).expect("old"),
            );
            let new = FullMsgId::new(
                p_chat,
                MsgId::try_new(i64::try_from(rng.next_usize(500) + 1).unwrap_or(1)).expect("new"),
            );
            rekeys.push((old, new));
        }
        for m in -12_i64..=5_i64 {
            if m == 0 {
                continue;
            }
            let anchor = FullMsgId::new(p_chat, MsgId::try_new(m).expect("msg"));
            let mut expected = anchor;
            for &(old, new) in &rekeys {
                if expected == old {
                    expected = new;
                }
            }
            assert_eq!(
                fold_rekey_anchor(anchor, &rekeys),
                expected,
                "rekey parity failed seed {seed:#x}"
            );
        }
    }
}

fn ref_strip_tracking(url: &str) -> String {
    let frag_ix = url.find('#').unwrap_or(url.len());
    let Some(q_ix) = url[..frag_ix].find('?') else {
        return url.to_owned();
    };
    let after_scheme = if url.starts_with("https://") {
        8
    } else if url.starts_with("http://") {
        7
    } else {
        0
    };
    let auth_end = url[after_scheme..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |o| after_scheme + o);
    let host = url[after_scheme..auth_end].trim_end_matches('.');
    let path = &url[auth_end..q_ix];
    let kept: Vec<&str> = url[q_ix + 1..frag_ix]
        .split('&')
        .filter(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            let kl = k.to_ascii_lowercase();
            let drop_global = kl.starts_with("utm_")
                || matches!(
                    kl.as_str(),
                    "fbclid"
                        | "gclid"
                        | "dclid"
                        | "gbraid"
                        | "wbraid"
                        | "msclkid"
                        | "yclid"
                        | "igshid"
                        | "igsh"
                        | "mc_cid"
                        | "mc_eid"
                        | "_hsenc"
                        | "_hsmi"
                );
            let is_yt = host.eq_ignore_ascii_case("youtube.com")
                || host.eq_ignore_ascii_case("youtu.be")
                || host.ends_with(".youtube.com");
            let is_tw = host.eq_ignore_ascii_case("x.com")
                || host.eq_ignore_ascii_case("twitter.com")
                || host.ends_with(".x.com");
            let drop_si = kl == "si" && (is_yt || host.eq_ignore_ascii_case("open.spotify.com"));
            let drop_feat = kl == "feature" && is_yt && v.eq_ignore_ascii_case("share");
            let drop_tw = is_tw
                && (matches!(kl.as_str(), "ref_src" | "ref_url")
                    || (matches!(kl.as_str(), "s" | "t") && path.contains("/status/")));
            !(drop_global || drop_si || drop_feat || drop_tw)
        })
        .collect();
    if kept.is_empty() {
        format!("{}{}", &url[..q_ix], &url[frag_ix..])
    } else {
        format!("{}?{}{}", &url[..q_ix], kept.join("&"), &url[frag_ix..])
    }
}

#[test]
fn parity_ab_urls_across_six_seeds() {
    let urls = [
        "https://youtu.be/dQw4w9WgXcQ?si=track123&t=42#top",
        "https://www.youtube.com/watch?v=abc&feature=share&utm_source=tg",
        "https://x.com/rustlang/status/12345?s=20&t=xyz&keep=1",
        "https://example.org/docs?utm_medium=social&id=99&fbclid=aaa",
        "https://open.spotify.com/track/1?si=sp99",
    ];
    let safety_cases = [
        ("  C:\\Windows\\system32", true),
        ("ms-msdt:id", true),
        ("JavaScript:alert(1)", true),
        ("file:///etc/passwd", true),
        ("davs://share.local/a", true),
        ("https://luxurygram.example/path", false),
        ("tg://resolve?domain=luxury", false),
        ("not-a-scheme/relative", false),
    ];
    for &seed in &SEEDS {
        let mut rng = SplitMix64(seed);
        for _ in 0..16 {
            let u = urls[rng.next_usize(urls.len())];
            assert_eq!(
                strip_tracking_params(u).as_str(),
                ref_strip_tracking(u),
                "strip parity seed {seed:#x}"
            );
            let (cand, expected_unsafe) = safety_cases[rng.next_usize(safety_cases.len())];
            assert_eq!(
                is_unsafe_external_url(cand),
                expected_unsafe,
                "URL safety parity seed {seed:#x}"
            );
        }
    }
}

#[test]
fn parity_ab_ghost_scheduling_across_six_seeds() {
    let a = AccountId::try_new(99).expect("account");
    let mut engine = GhostEngine::new(GhostConfig::default());
    engine.set_use_global_profile(GhostScopeMode::PerAccount);
    engine
        .set_profile(
            Some(a),
            GhostProfile {
                flags: GhostFlags::PACKET_MASK,
                send_without_sound: GhostSendWithoutSound::InGhostMode,
                read_behavior: GhostReadBehavior::UseScheduledMessages,
                suggest_before_story: false,
            },
        )
        .expect("set ghost");

    let kinds = [
        GhostScheduleKind::Regular,
        GhostScheduleKind::QuickReply,
        GhostScheduleKind::WelcomeTemplate,
        GhostScheduleKind::TtlViewOnce,
        GhostScheduleKind::TonDice,
        GhostScheduleKind::EphemeralBotCommand,
    ];
    for &seed in &SEEDS {
        let mut rng = SplitMix64(seed);
        for _ in 0..16 {
            let kind = kinds[rng.next_usize(kinds.len())];
            let existing = if rng.next_usize(5) == 0 {
                Some(1_765_001_000_i64)
            } else {
                None
            };
            let file_bytes = if rng.next_usize(2) == 0 {
                0
            } else {
                (rng.next_u64() % 100_000_000) + 1
            };
            let proxy = if rng.next_usize(2) == 0 {
                ProxyPresence::Proxied
            } else {
                ProxyPresence::Direct
            };
            let now = 1_765_000_000_i64;
            let got = engine.apply_ghost_scheduling(
                a,
                GhostScheduleInput {
                    kind,
                    existing_schedule_date: existing,
                    total_file_bytes: file_bytes,
                    proxy,
                },
                now,
            );
            let ref_expected = if kind != GhostScheduleKind::Regular || existing.is_some() {
                None
            } else {
                let base = if file_bytes == 0 {
                    GHOST_BASE_SCHEDULE_DELAY_SECS
                } else {
                    let s = file_bytes
                        .saturating_mul(7)
                        .div_ceil(10 * 1024 * 1024)
                        .max(6);
                    GHOST_BASE_SCHEDULE_DELAY_SECS + i64::try_from(s).unwrap_or(3600) + 1
                };
                let adj = if proxy == ProxyPresence::Proxied {
                    (base * 6 + 4) / 5
                } else {
                    base
                };
                Some(now + adj)
            };
            assert_eq!(got, ref_expected, "ghost schedule parity seed {seed:#x}");
        }
    }
}
