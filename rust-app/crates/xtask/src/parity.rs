//! Cross-crate parity checks across `design-tokens`, `l10n`, `domain`, and `assets/icons`.

use std::collections::{BTreeMap, HashSet};

use anyhow::{Result, bail};
use luxurygram_design_tokens::{
    CLASSIC_DARK, DAYLIGHT, DIALOGS_PHOTO_SIZE, DIALOGS_ROW_HEIGHT, ICON_PICKER_ICON_SIZE,
    MSG_MAX_WIDTH, OBSIDIAN_GOLD, PEER_IDENTITY_PALETTE, TINTED_BLUE, ThemePaletteTokens,
    ThemePreset as TokenThemePreset, ThemeTone, WINDOW_FILTERS_WIDTH, blend_over,
    wcag_contrast_ratio,
};
use luxurygram_domain::ThemePreset as DomainThemePreset;
use luxurygram_l10n::{
    LangKey, Locale, PluralCategory, classify_plural, contains_legacy_brand, format_deleted_count,
    format_unread_count, lookup, translate,
};

use crate::assets::{self, AssetManifest};
use crate::workspace::WorkspacePaths;

/// Summary report emitted by `xtask check-parity`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParityReport {
    /// Number of curated theme presets verified (`4`).
    pub(crate) theme_presets: usize,
    /// Number of peer identity palette colors verified (`8`).
    pub(crate) peer_palette_colors: usize,
    /// Number of localization keys verified across EN+RU (`LangKey::COUNT`).
    pub(crate) l10n_keys: usize,
    /// Number of synced application icon variants verified (`12`).
    pub(crate) app_icons: usize,
    /// Number of synced brand assets verified (`6`).
    pub(crate) brand_assets: usize,
    /// Number of synced UI, folder, and common icons verified (`97`).
    pub(crate) ui_icons: usize,
}

/// Executes all `design-tokens`, `l10n`, and `assets/icons` parity checks.
///
/// # Errors
///
/// Returns an error if any theme contrast, layout scalar, EN/RU translation parity,
/// placeholder balance, brand check, or synced icon asset verification fails.
pub(crate) fn run_parity_checks(paths: &WorkspacePaths) -> Result<ParityReport> {
    let (theme_presets, peer_palette_colors) = check_design_tokens_parity()?;
    let l10n_keys = check_l10n_parity()?;
    let manifest: AssetManifest = assets::verify_synced_assets(paths)?;

    Ok(ParityReport {
        theme_presets,
        peer_palette_colors,
        l10n_keys,
        app_icons: manifest.app_icons.len(),
        brand_assets: manifest.brand_assets.len(),
        ui_icons: manifest.ui_icons.len(),
    })
}

fn check_design_tokens_parity() -> Result<(usize, usize)> {
    if TokenThemePreset::ALL.len() != 4 {
        bail!(
            "expected 4 theme presets in luxurygram-design-tokens, found {}",
            TokenThemePreset::ALL.len()
        );
    }
    if PEER_IDENTITY_PALETTE.len() != 8 {
        bail!(
            "expected 8 peer identity colors, found {}",
            PEER_IDENTITY_PALETTE.len()
        );
    }

    let domain_presets = [
        (
            DomainThemePreset::ObsidianGold,
            TokenThemePreset::ObsidianGold,
        ),
        (
            DomainThemePreset::ClassicDark,
            TokenThemePreset::ClassicDark,
        ),
        (DomainThemePreset::TintedBlue, TokenThemePreset::TintedBlue),
        (DomainThemePreset::Daylight, TokenThemePreset::Daylight),
    ];

    let mut ids = HashSet::new();
    for (_, token_preset) in domain_presets {
        let id = token_preset.id();
        let name = token_preset.display_name();
        if id.is_empty() || name.is_empty() {
            bail!("empty id/display_name on theme preset {token_preset:?}");
        }
        if !ids.insert(id) {
            bail!("duplicate theme preset id `{id}`");
        }
        if assets::has_legacy_brand_leak(id) || assets::has_legacy_brand_leak(name) {
            bail!("legacy brand leak in theme preset `{id}` / `{name}`");
        }
        verify_palette_invariants(id, token_preset.palette())?;
    }

    if OBSIDIAN_GOLD.tone != ThemeTone::Dark
        || CLASSIC_DARK.tone != ThemeTone::Dark
        || TINTED_BLUE.tone != ThemeTone::Dark
        || DAYLIGHT.tone != ThemeTone::Light
    {
        bail!("theme polarity mismatch among curated presets");
    }

    let expected_scalars = [
        ("ICON_PICKER_ICON_SIZE", ICON_PICKER_ICON_SIZE, 64.0_f32),
        ("DIALOGS_ROW_HEIGHT", DIALOGS_ROW_HEIGHT, 62.0_f32),
        ("DIALOGS_PHOTO_SIZE", DIALOGS_PHOTO_SIZE, 46.0_f32),
        ("MSG_MAX_WIDTH", MSG_MAX_WIDTH, 430.0_f32),
        ("WINDOW_FILTERS_WIDTH", WINDOW_FILTERS_WIDTH, 72.0_f32),
    ];
    for (name, actual, expected) in expected_scalars {
        if (actual - expected).abs() > f32::EPSILON {
            bail!("design token `{name}` expected {expected}, found {actual}");
        }
    }

    Ok((TokenThemePreset::ALL.len(), PEER_IDENTITY_PALETTE.len()))
}

fn verify_palette_invariants(id: &str, p: &ThemePaletteTokens) -> Result<()> {
    if p.window_bg & 0xff != 0xff {
        bail!("theme `{id}` window_bg must be opaque");
    }

    let body = wcag_contrast_ratio(p.fg_primary, p.window_bg);
    if body < 7.0 {
        bail!("theme `{id}` primary text contrast too low ({body:.2})");
    }

    let msg_in = wcag_contrast_ratio(p.history_text_in_fg, p.msg_in_bg);
    if msg_in < 7.0 {
        bail!("theme `{id}` incoming bubble contrast too low ({msg_in:.2})");
    }

    let msg_out = wcag_contrast_ratio(p.history_text_out_fg, p.msg_out_bg);
    if msg_out < 4.5 {
        bail!("theme `{id}` outgoing bubble contrast too low ({msg_out:.2})");
    }

    let dialog = wcag_contrast_ratio(p.dialogs_name_fg, p.dialogs_bg);
    if dialog < 7.0 {
        bail!("theme `{id}` dialog title contrast too low ({dialog:.2})");
    }

    let active_bg = blend_over(p.dialogs_active, p.dialogs_bg);
    let active_dialog = wcag_contrast_ratio(p.dialogs_name_fg_active, active_bg);
    let min_active = match p.tone {
        ThemeTone::Light => 2.9,
        ThemeTone::Dark => 4.5,
        other => bail!("unsupported theme tone {other:?}"),
    };
    if active_dialog < min_active {
        bail!("theme `{id}` active dialog contrast too low ({active_dialog:.2})");
    }

    Ok(())
}

fn check_l10n_parity() -> Result<usize> {
    if Locale::ALL != [Locale::En, Locale::Ru] {
        bail!("unexpected Locale::ALL configuration");
    }
    if LangKey::ALL.len() != LangKey::COUNT {
        bail!(
            "LangKey::ALL len ({}) != LangKey::COUNT ({})",
            LangKey::ALL.len(),
            LangKey::COUNT
        );
    }

    let mut seen_variants = HashSet::new();
    let mut seen_wires = HashSet::new();

    for &key in LangKey::ALL {
        if !seen_variants.insert(key) {
            bail!("duplicate LangKey variant {key:?}");
        }
        let wire = key.wire_key();
        if wire.is_empty() || !seen_wires.insert(wire) {
            bail!("empty or duplicate wire key `{wire}` for {key:?}");
        }

        let en = translate(Locale::En, key);
        let ru = translate(Locale::Ru, key);

        for (locale, text) in [(Locale::En, en), (Locale::Ru, ru)] {
            if text.trim().is_empty() {
                bail!("empty translation for {key:?} ({wire}) in {locale}");
            }
            if contains_legacy_brand(text) || assets::has_legacy_brand_leak(text) {
                bail!("legacy AyuGram branding leaked in {key:?} ({locale}): {text}");
            }
            if lookup(locale, key) != text {
                bail!("lookup and translate disagree for {key:?} ({locale})");
            }
        }

        let en_placeholders = extract_placeholders(en)?;
        let ru_placeholders = extract_placeholders(ru)?;
        if en_placeholders != ru_placeholders {
            bail!(
                "placeholder parity mismatch for {key:?} ({wire}): EN={en_placeholders:?}, RU={ru_placeholders:?}"
            );
        }
    }

    check_plural_parity()?;

    Ok(LangKey::COUNT)
}

fn extract_placeholders(text: &str) -> Result<BTreeMap<String, usize>> {
    let mut counts = BTreeMap::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            bail!("unclosed placeholder brace in localized string `{text}`");
        };
        let token = &after_open[..close];
        if token.is_empty() || token.contains('{') {
            bail!("malformed placeholder `{{{token}}}` in localized string `{text}`");
        }
        *counts.entry(token.to_owned()).or_insert(0_usize) += 1;
        rest = &after_open[close + 1..];
    }
    Ok(counts)
}

fn check_plural_parity() -> Result<()> {
    let en_cases = [
        (0_u64, PluralCategory::Other),
        (1, PluralCategory::One),
        (2, PluralCategory::Other),
        (5, PluralCategory::Other),
        (21, PluralCategory::Other),
    ];
    for (n, expected) in en_cases {
        let got = classify_plural(Locale::En, n);
        if got != expected {
            bail!("EN plural mismatch for {n}: expected {expected:?}, got {got:?}");
        }
    }

    let ru_cases = [
        (0_u64, PluralCategory::Many),
        (1, PluralCategory::One),
        (2, PluralCategory::Few),
        (4, PluralCategory::Few),
        (5, PluralCategory::Many),
        (11, PluralCategory::Many),
        (14, PluralCategory::Many),
        (21, PluralCategory::One),
        (22, PluralCategory::Few),
        (25, PluralCategory::Many),
        (101, PluralCategory::One),
    ];
    for (n, expected) in ru_cases {
        let got = classify_plural(Locale::Ru, n);
        if got != expected {
            bail!("RU plural mismatch for {n}: expected {expected:?}, got {got:?}");
        }
        if format_unread_count(Locale::Ru, n).is_empty()
            || format_deleted_count(Locale::Ru, n).is_empty()
        {
            bail!("empty pluralized output for RU count {n}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{check_design_tokens_parity, check_l10n_parity, extract_placeholders};

    #[test]
    fn design_tokens_and_l10n_parity_pass() {
        let (themes, palette) = check_design_tokens_parity().expect("design-tokens parity");
        assert_eq!(themes, 4, "expected 4 theme presets");
        assert_eq!(palette, 8, "expected 8 peer palette entries");

        let keys = check_l10n_parity().expect("l10n parity");
        assert!(
            keys >= 300,
            "expected comprehensive l10n key catalog, got {keys}"
        );
    }

    #[test]
    fn placeholder_extractor_validates_balanced_braces() {
        let parsed = extract_placeholders("Hello {user}, {count} left").expect("valid tokens");
        assert_eq!(parsed.get("user"), Some(&1), "user placeholder count");
        assert_eq!(parsed.get("count"), Some(&1), "count placeholder count");
        assert!(
            extract_placeholders("broken {unclosed").is_err(),
            "must reject unclosed placeholder"
        );
    }
}
