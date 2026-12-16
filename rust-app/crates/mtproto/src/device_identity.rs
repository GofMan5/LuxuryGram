//! Official `tdesktop`-parity `initConnection` device model, OS version, and locale helpers.

use compact_str::CompactString;

const GENERIC_DMI_PLACEHOLDERS: &[&str] = &[
    "system product name",
    "to be filled by o.e.m.",
    "to be filled by o.e.m",
    "to be filled by oem",
    "default string",
    "all series",
    "system version",
    "base board product name",
    "not applicable",
    "not specified",
    "none",
    "oem",
    "o.e.m.",
    "unknown",
    "invalid",
];

const WIN11_MIN_BUILD: u64 = 22_000;

#[cfg(target_pointer_width = "64")]
const DEFAULT_PC_DEVICE_MODEL: &str = "PC 64bit";
#[cfg(not(target_pointer_width = "64"))]
const DEFAULT_PC_DEVICE_MODEL: &str = "PC 32bit";

/// Detects the Telegram `initConnection` `device_model` string using safe platform metadata.
///
/// Mirrors `tdesktop`: prefers non-placeholder OEM system product names, falls back to the
/// motherboard product identifier (e.g. `H510M H`), and finally falls back to `"PC 64bit"`.
pub fn detect_device_model() -> CompactString {
    #[cfg(target_os = "windows")]
    {
        let (product, board) = read_windows_dmi_strings();
        sanitize_device_model(product.as_deref(), board.as_deref())
    }
    #[cfg(target_os = "linux")]
    {
        let product = std::fs::read_to_string("/sys/devices/virtual/dmi/id/product_name").ok();
        let board = std::fs::read_to_string("/sys/devices/virtual/dmi/id/board_name").ok();
        sanitize_device_model(product.as_deref(), board.as_deref())
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        CompactString::const_new(DEFAULT_PC_DEVICE_MODEL)
    }
}

/// Detects the Telegram `initConnection` `system_version` string (`"Windows 11 x64"`, etc.).
pub fn detect_system_version() -> CompactString {
    let info = os_info::get();
    #[cfg(target_os = "windows")]
    let registry_build = read_windows_current_build_number();
    #[cfg(not(target_os = "windows"))]
    let registry_build = None;

    format_os_system_version(&info, registry_build, target_arch_label())
}

pub(crate) const fn target_arch_label() -> &'static str {
    #[cfg(target_arch = "x86_64")]
    {
        "x64"
    }
    #[cfg(target_arch = "aarch64")]
    {
        "arm64"
    }
    #[cfg(target_arch = "x86")]
    {
        "x86"
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "x86")))]
    {
        std::env::consts::ARCH
    }
}

pub(crate) fn format_init_app_version(configured: &str) -> String {
    let trimmed = configured.trim();
    let version = if trimmed.is_empty() {
        crate::config::UPSTREAM_APP_VERSION
    } else {
        trimmed
    };
    let arch = target_arch_label();
    if version
        .strip_suffix(arch)
        .is_some_and(|prefix| prefix.ends_with(' '))
    {
        version.to_owned()
    } else {
        format!("{version} {arch}")
    }
}

pub(crate) fn sanitize_device_model(
    product_name: Option<&str>,
    board_name: Option<&str>,
) -> CompactString {
    clean_dmi_candidate(product_name)
        .or_else(|| clean_dmi_candidate(board_name))
        .unwrap_or_else(|| CompactString::const_new(DEFAULT_PC_DEVICE_MODEL))
}

fn clean_dmi_candidate(raw: Option<&str>) -> Option<CompactString> {
    let raw_str = raw?;
    let sanitized: String = raw_str
        .chars()
        .filter(|ch| *ch != '\0' && !ch.is_control())
        .collect();
    let collapsed = sanitized.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }

    let lowered = collapsed.to_ascii_lowercase();
    if GENERIC_DMI_PLACEHOLDERS
        .iter()
        .any(|placeholder| lowered == *placeholder)
    {
        return None;
    }

    Some(CompactString::from(collapsed))
}

#[cfg(target_os = "windows")]
fn read_windows_dmi_strings() -> (Option<String>, Option<String>) {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;

    let Ok(bios_key) =
        RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("HARDWARE\\DESCRIPTION\\System\\BIOS")
    else {
        return (None, None);
    };

    let product = bios_key.get_value::<String, _>("SystemProductName").ok();
    let board = bios_key.get_value::<String, _>("BaseBoardProduct").ok();
    (product, board)
}

#[cfg(target_os = "windows")]
fn read_windows_current_build_number() -> Option<u64> {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;

    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
        .ok()?;
    for value_name in ["CurrentBuildNumber", "CurrentBuild"] {
        if let Ok(raw) = key.get_value::<String, _>(value_name)
            && let Ok(parsed) = raw.trim().parse::<u64>()
        {
            return Some(parsed);
        }
    }
    None
}

pub(crate) fn format_windows_system_version(
    version: &os_info::Version,
    registry_build: Option<u64>,
    arch: &str,
) -> CompactString {
    let (major, minor, os_build) = match version {
        os_info::Version::Semantic(maj, min, build) => (*maj, *min, *build),
        _ => (10, 0, 0),
    };
    let effective_build = registry_build.map_or(os_build, |build| build.max(os_build));

    let label = match (major, minor) {
        (m, _) if m > 10 => format!("Windows {m} {arch}"),
        (10, _) if effective_build >= WIN11_MIN_BUILD => format!("Windows 11 {arch}"),
        (10, _) => format!("Windows 10 {arch}"),
        (6, 3) => format!("Windows 8.1 {arch}"),
        (6, 2) => format!("Windows 8 {arch}"),
        (6, 1) => format!("Windows 7 {arch}"),
        _ => format!("Windows {arch}"),
    };
    CompactString::from(label)
}

pub(crate) fn format_os_system_version(
    info: &os_info::Info,
    registry_build: Option<u64>,
    arch: &str,
) -> CompactString {
    match info.os_type() {
        os_info::Type::Windows => {
            format_windows_system_version(info.version(), registry_build, arch)
        }
        os_info::Type::Macos => match info.version() {
            os_info::Version::Semantic(maj, min, pat) => {
                CompactString::from(format!("macOS {maj}.{min}.{pat}"))
            }
            _ => CompactString::from(format!("macOS {arch}")),
        },
        os_info::Type::Unknown => CompactString::from(format!("{} {arch}", std::env::consts::OS)),
        other => match info.version() {
            os_info::Version::Unknown => CompactString::from(format!("{other} {arch}")),
            ver => CompactString::from(format!("{other} {ver} {arch}")),
        },
    }
}

pub(crate) fn primary_locale_subtag(raw: &str) -> CompactString {
    let token = raw
        .trim()
        .split(['-', '_', '.', '@', ' '])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let valid_len = matches!(token.len(), 2 | 3);
    if !valid_len || token == "posix" || !token.bytes().all(|byte| byte.is_ascii_lowercase()) {
        return CompactString::const_new("en");
    }
    CompactString::from(token)
}

pub(crate) fn detect_system_lang_code() -> CompactString {
    let sys = std::panic::catch_unwind(locate_locale::system).unwrap_or_default();
    if !sys.trim().is_empty() {
        return primary_locale_subtag(&sys);
    }
    let user = std::panic::catch_unwind(locate_locale::user).unwrap_or_default();
    primary_locale_subtag(&user)
}

pub(crate) fn detect_user_lang_code() -> CompactString {
    let user = std::panic::catch_unwind(locate_locale::user).unwrap_or_default();
    if !user.trim().is_empty() {
        return primary_locale_subtag(&user);
    }
    detect_system_lang_code()
}
