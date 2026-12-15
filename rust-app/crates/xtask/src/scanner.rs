//! Automated Rust source scanner enforcing `#![forbid(unsafe_code)]`, `[lints] workspace = true`,
//! zero `unsafe` keywords, and zero `todo!()` / `unimplemented!()` stubs across `crates/`.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// Single violation found while scanning workspace crates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScanViolation {
    /// Source or manifest file path where the violation occurred.
    pub(crate) path: PathBuf,
    /// 1-based line number (`0` for crate-level Cargo.toml checks).
    pub(crate) line: usize,
    /// Short rule identifier (`"workspace-lints"`, `"forbid-unsafe"`, `"unsafe-keyword"`, `"zero-stubs"`).
    pub(crate) rule: &'static str,
    /// Human-readable description of the violation.
    pub(crate) detail: String,
}

/// Result summary from scanning all crates under `rust-app/crates/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScanReport {
    /// Total number of crates inspected.
    pub(crate) crates_checked: usize,
    /// Total number of `.rs` files inspected.
    pub(crate) files_checked: usize,
    /// List of policy violations (empty when passing).
    pub(crate) violations: Vec<ScanViolation>,
}

const FFI_BOUNDARY_CRATE: &str = "win-capture-guard";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnsafePolicy {
    Forbid,
    SingleAuditedBoundary,
}

/// Scans every crate under `crates_dir` for safety, lint configuration, and zero-stub compliance.
///
/// # Errors
///
/// Returns an error if reading crate directories, manifests, or Rust source files fails.
pub(crate) fn scan_crates(crates_dir: &Path) -> Result<ScanReport> {
    if !crates_dir.is_dir() {
        bail!("crates directory not found: {}", crates_dir.display());
    }

    let mut crate_dirs = Vec::new();
    for entry in fs::read_dir(crates_dir)
        .with_context(|| format!("failed reading {}", crates_dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() && path.join("Cargo.toml").is_file() {
            crate_dirs.push(path);
        }
    }
    crate_dirs.sort();

    let mut crates_checked = 0_usize;
    let mut files_checked = 0_usize;
    let mut violations = Vec::new();

    for crate_dir in crate_dirs {
        crates_checked += 1;
        let crate_name = crate_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let policy = if crate_name == FFI_BOUNDARY_CRATE {
            UnsafePolicy::SingleAuditedBoundary
        } else {
            UnsafePolicy::Forbid
        };

        check_crate_manifest(&crate_dir, policy, &mut violations)?;
        check_crate_roots(&crate_dir, policy, &mut violations)?;

        let mut boundary_unsafe_count = 0_usize;
        for sub in ["src", "tests", "benches", "examples"] {
            let sub_dir = crate_dir.join(sub);
            if !sub_dir.is_dir() {
                continue;
            }
            let mut rs_files = Vec::new();
            collect_rs_files(&sub_dir, &mut rs_files)?;
            rs_files.sort();

            for rs_file in rs_files {
                files_checked += 1;
                let source = fs::read_to_string(&rs_file)
                    .with_context(|| format!("failed reading {}", rs_file.display()))?;
                boundary_unsafe_count +=
                    scan_rust_source_with_policy(&rs_file, &source, policy, &mut violations);
            }
        }

        if policy == UnsafePolicy::SingleAuditedBoundary && boundary_unsafe_count > 1 {
            violations.push(ScanViolation {
                path: crate_dir.join("src").join("lib.rs"),
                line: 1,
                rule: "boundary-unsafe-budget",
                detail: format!(
                    "FFI boundary crate `{FFI_BOUNDARY_CRATE}` exceeded single audited `unsafe` block budget ({boundary_unsafe_count} found)"
                ),
            });
        }
    }

    Ok(ScanReport {
        crates_checked,
        files_checked,
        violations,
    })
}

fn check_crate_manifest(
    crate_dir: &Path,
    policy: UnsafePolicy,
    violations: &mut Vec<ScanViolation>,
) -> Result<()> {
    let manifest_path = crate_dir.join("Cargo.toml");
    let raw = fs::read_to_string(&manifest_path)
        .with_context(|| format!("failed reading {}", manifest_path.display()))?;
    let parsed: toml::Value = toml::from_str(&raw)
        .with_context(|| format!("failed parsing {}", manifest_path.display()))?;

    let inherits_workspace_lints = parsed
        .get("lints")
        .and_then(|lints| lints.get("workspace"))
        .and_then(toml::Value::as_bool)
        == Some(true);

    if policy == UnsafePolicy::Forbid {
        if !inherits_workspace_lints {
            violations.push(ScanViolation {
                path: manifest_path,
                line: 0,
                rule: "workspace-lints",
                detail: "missing `[lints] workspace = true`".to_owned(),
            });
        }
        return Ok(());
    }

    let has_unsafe_op_lint = parsed
        .get("lints")
        .and_then(|lints| lints.get("rust"))
        .and_then(|rust| rust.get("unsafe_op_in_unsafe_fn"))
        .and_then(toml::Value::as_str)
        .is_some_and(|level| matches!(level, "warn" | "deny" | "forbid"));

    let has_undoc_unsafe_lint = parsed
        .get("lints")
        .and_then(|lints| lints.get("clippy"))
        .and_then(|clippy| clippy.get("undocumented_unsafe_blocks"))
        .and_then(toml::Value::as_str)
        .is_some_and(|level| matches!(level, "warn" | "deny" | "forbid"));

    if !inherits_workspace_lints && (!has_unsafe_op_lint || !has_undoc_unsafe_lint) {
        violations.push(ScanViolation {
            path: manifest_path,
            line: 0,
            rule: "boundary-lints",
            detail: "FFI boundary crate must configure `unsafe_op_in_unsafe_fn` and `undocumented_unsafe_blocks` lints".to_owned(),
        });
    }
    Ok(())
}

fn check_crate_roots(
    crate_dir: &Path,
    policy: UnsafePolicy,
    violations: &mut Vec<ScanViolation>,
) -> Result<()> {
    let lib_rs = crate_dir.join("src").join("lib.rs");
    let main_rs = crate_dir.join("src").join("main.rs");
    let mut found_root = false;

    for root in [lib_rs, main_rs] {
        if !root.is_file() {
            continue;
        }
        found_root = true;
        if policy == UnsafePolicy::Forbid {
            let source = fs::read_to_string(&root)
                .with_context(|| format!("failed reading {}", root.display()))?;
            if !contains_forbid_unsafe_code(&source) {
                violations.push(ScanViolation {
                    path: root,
                    line: 1,
                    rule: "forbid-unsafe",
                    detail: "crate root missing `#![forbid(unsafe_code)]`".to_owned(),
                });
            }
        }
    }

    if !found_root {
        violations.push(ScanViolation {
            path: crate_dir.join("src"),
            line: 0,
            rule: "crate-root",
            detail: "missing `src/lib.rs` and `src/main.rs`".to_owned(),
        });
    }
    Ok(())
}

pub(crate) fn contains_forbid_unsafe_code(source: &str) -> bool {
    let code_only = strip_rust_trivia(source, LiteralHandling::Keep);
    let compact: String = code_only.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("#![forbid(unsafe_code)]")
}

#[cfg(test)]
pub(crate) fn scan_rust_source(path: &Path, source: &str, violations: &mut Vec<ScanViolation>) {
    let _ = scan_rust_source_with_policy(path, source, UnsafePolicy::Forbid, violations);
}

pub(crate) fn scan_rust_source_with_policy(
    path: &Path,
    source: &str,
    policy: UnsafePolicy,
    violations: &mut Vec<ScanViolation>,
) -> usize {
    let original_lines: Vec<&str> = source.lines().collect();
    let stripped = strip_rust_trivia(source, LiteralHandling::BlankOut);
    let mut unsafe_count = 0_usize;
    for (zero_idx, line) in stripped.lines().enumerate() {
        let line_no = zero_idx + 1;
        unsafe_count +=
            scan_stripped_line(path, line_no, line, &original_lines, policy, violations);
    }
    unsafe_count
}

fn scan_stripped_line(
    path: &Path,
    line_no: usize,
    line: &str,
    original_lines: &[&str],
    policy: UnsafePolicy,
    violations: &mut Vec<ScanViolation>,
) -> usize {
    let bytes = line.as_bytes();
    let mut idx = 0_usize;
    let mut unsafe_count = 0_usize;

    while idx < bytes.len() {
        let b = bytes[idx];
        if is_ident_start(b) {
            let start = idx;
            idx += 1;
            while idx < bytes.len() && is_ident_continue(bytes[idx]) {
                idx += 1;
            }
            let ident = &line[start..idx];
            if ident == "unsafe" {
                unsafe_count += 1;
                match policy {
                    UnsafePolicy::Forbid => {
                        violations.push(ScanViolation {
                            path: path.to_path_buf(),
                            line: line_no,
                            rule: "unsafe-keyword",
                            detail: "found `unsafe` token outside comments/strings".to_owned(),
                        });
                    }
                    UnsafePolicy::SingleAuditedBoundary => {
                        if !has_preceding_safety_comment(original_lines, line_no) {
                            violations.push(ScanViolation {
                                path: path.to_path_buf(),
                                line: line_no,
                                rule: "missing-safety-comment",
                                detail:
                                    "boundary `unsafe` block missing preceding `// SAFETY:` comment"
                                        .to_owned(),
                            });
                        }
                    }
                }
            } else if ident == "todo" || ident == "unimplemented" {
                let mut look = idx;
                while look < bytes.len() && bytes[look].is_ascii_whitespace() {
                    look += 1;
                }
                if bytes.get(look) == Some(&b'!') {
                    violations.push(ScanViolation {
                        path: path.to_path_buf(),
                        line: line_no,
                        rule: "zero-stubs",
                        detail: format!("found `{ident}!()` stub macro"),
                    });
                }
            }
        } else {
            idx += 1;
        }
    }
    unsafe_count
}

fn has_preceding_safety_comment(original_lines: &[&str], line_no: usize) -> bool {
    let end = line_no.min(original_lines.len());
    let mut idx = end.saturating_sub(1);
    if original_lines
        .get(idx)
        .is_some_and(|line| line.contains("// SAFETY:"))
    {
        return true;
    }
    let mut inspected = 0_usize;
    while idx > 0 && inspected < 24 {
        idx -= 1;
        inspected += 1;
        let trimmed = original_lines[idx].trim();
        if trimmed.contains("// SAFETY:") {
            return true;
        }
        if !trimmed.starts_with("//") && !trimmed.is_empty() {
            break;
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LiteralHandling {
    Keep,
    BlankOut,
}

fn strip_rust_trivia(source: &str, literal_handling: LiteralHandling) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut idx = 0_usize;

    while idx < bytes.len() {
        let b = bytes[idx];

        // Line comment `// ...`
        if b == b'/' && bytes.get(idx + 1) == Some(&b'/') {
            idx += 2;
            out.push_str("  ");
            while idx < bytes.len() && bytes[idx] != b'\n' {
                out.push(' ');
                idx += 1;
            }
            continue;
        }

        // Nested block comment `/* ... */`
        if b == b'/' && bytes.get(idx + 1) == Some(&b'*') {
            idx += 2;
            out.push_str("  ");
            let mut depth = 1_usize;
            while idx < bytes.len() && depth > 0 {
                if bytes[idx] == b'/' && bytes.get(idx + 1) == Some(&b'*') {
                    depth += 1;
                    out.push_str("  ");
                    idx += 2;
                } else if bytes[idx] == b'*' && bytes.get(idx + 1) == Some(&b'/') {
                    depth -= 1;
                    out.push_str("  ");
                    idx += 2;
                } else {
                    push_blank_preserving_newline(&mut out, bytes[idx]);
                    idx += 1;
                }
            }
            continue;
        }

        if literal_handling == LiteralHandling::BlankOut {
            // Raw string literals: `r"..."`, `r#"..."#`, `br#"..."#`, `cr#"..."#`
            if let Some((prefix_len, hashes)) = detect_raw_string_start(bytes, idx) {
                for _ in 0..prefix_len {
                    out.push(' ');
                }
                idx += prefix_len;
                while idx < bytes.len() {
                    let cur = bytes[idx];
                    push_blank_preserving_newline(&mut out, cur);
                    idx += 1;
                    if cur == b'"' && has_n_hashes(bytes, idx, hashes) {
                        for _ in 0..hashes {
                            out.push(' ');
                        }
                        idx += hashes;
                        break;
                    }
                }
                continue;
            }

            // Byte/C string literal prefix `b"..."` / `c"..."`
            if (b == b'b' || b == b'c')
                && bytes.get(idx + 1) == Some(&b'"')
                && (idx == 0 || !is_ident_continue(bytes[idx - 1]))
            {
                out.push(' ');
                idx += 1;
            }

            // Normal string literal `"..."`
            if bytes.get(idx) == Some(&b'"') {
                out.push(' ');
                idx += 1;
                while idx < bytes.len() {
                    let cur = bytes[idx];
                    push_blank_preserving_newline(&mut out, cur);
                    idx += 1;
                    if cur == b'\\' && idx < bytes.len() {
                        push_blank_preserving_newline(&mut out, bytes[idx]);
                        idx += 1;
                    } else if cur == b'"' {
                        break;
                    }
                }
                continue;
            }

            // Char or byte literal (`'a'`, `'\''`, `b'a'`), avoiding lifetimes (`'static`, `'a`)
            if let Some(char_lit_len) = detect_char_literal_len(source, idx) {
                for offset in 0..char_lit_len {
                    push_blank_preserving_newline(&mut out, bytes[idx + offset]);
                }
                idx += char_lit_len;
                continue;
            }
        }

        // Preserve valid UTF-8 characters when passing non-trivia code through.
        let ch = source[idx..].chars().next().unwrap_or(' ');
        out.push(ch);
        idx += ch.len_utf8();
    }

    out
}

fn push_blank_preserving_newline(out: &mut String, byte: u8) {
    if byte == b'\n' {
        out.push('\n');
    } else {
        out.push(' ');
    }
}

fn detect_raw_string_start(bytes: &[u8], idx: usize) -> Option<(usize, usize)> {
    if idx > 0 && is_ident_continue(bytes[idx - 1]) {
        return None;
    }
    let after_prefix = if bytes[idx] == b'r' {
        idx + 1
    } else if (bytes[idx] == b'b' || bytes[idx] == b'c') && bytes.get(idx + 1) == Some(&b'r') {
        idx + 2
    } else {
        return None;
    };

    let mut pos = after_prefix;
    while bytes.get(pos) == Some(&b'#') {
        pos += 1;
    }
    if bytes.get(pos) == Some(&b'"') {
        Some((pos - idx + 1, pos - after_prefix))
    } else {
        None
    }
}

fn has_n_hashes(bytes: &[u8], idx: usize, hashes: usize) -> bool {
    bytes
        .get(idx..idx + hashes)
        .is_some_and(|slice| slice.iter().all(|&b| b == b'#'))
}

fn detect_char_literal_len(source: &str, idx: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    if bytes.get(idx) != Some(&b'\'') {
        return None;
    }
    let rest = &source[idx + 1..];
    if let Some(after_slash) = rest.strip_prefix('\\') {
        let mut cursor = 1_usize; // backslash
        let mut chars = after_slash.chars();
        let escaped = chars.next()?;
        if escaped == '\n' || escaped == '\r' {
            return None;
        }
        cursor += escaped.len_utf8();
        for ch in chars {
            if ch == '\n' || ch == '\r' || cursor > 16 {
                return None;
            }
            cursor += ch.len_utf8();
            if ch == '\'' {
                return Some(1 + cursor);
            }
        }
        None
    } else {
        let mut chars = rest.chars();
        let ch = chars.next()?;
        let close = chars.next()?;
        if ch != '\n' && ch != '\r' && ch != '\'' && close == '\'' {
            Some(1 + ch.len_utf8() + 1)
        } else {
            None
        }
    }
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("failed reading {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{contains_forbid_unsafe_code, scan_crates, scan_rust_source};
    use crate::workspace::WorkspacePaths;
    use std::path::PathBuf;

    #[test]
    fn scanner_ignores_comments_and_strings_and_catches_real_violations() {
        let clean = r##"
            //! Docs mentioning `unsafe` and `todo!()` safely.
            #![forbid(unsafe_code)]

            fn helper<'a>(text: &'a str) -> &'static str {
                let raw = r#"unsafe { todo!() }"#;
                let msg = "unimplemented!() inside string";
                let _ = (raw, msg, text, 'u');
                "ok"
            }
        "##;
        assert!(
            contains_forbid_unsafe_code(clean),
            "must detect #![forbid(unsafe_code)]"
        );
        let mut violations = Vec::new();
        scan_rust_source(&PathBuf::from("clean.rs"), clean, &mut violations);
        assert!(
            violations.is_empty(),
            "unexpected violations in clean fixture: {violations:?}"
        );

        let dirty = r#"
            fn bad() {
                unsafe { core::hint::unreachable_unchecked(); }
                todo!();
                unimplemented!("nope");
            }
        "#;
        let mut dirty_violations = Vec::new();
        scan_rust_source(&PathBuf::from("dirty.rs"), dirty, &mut dirty_violations);
        assert_eq!(
            dirty_violations.len(),
            3,
            "must catch unsafe, todo!, and unimplemented!"
        );
        assert_eq!(dirty_violations[0].line, 3, "unsafe line mismatch");
        assert_eq!(dirty_violations[1].line, 4, "todo line mismatch");
        assert_eq!(dirty_violations[2].line, 5, "unimplemented line mismatch");
    }

    #[test]
    fn scanner_detects_missing_workspace_lints_and_missing_forbid_unsafe() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock after epoch")
            .as_nanos();
        let tmp = std::env::temp_dir().join(format!(
            "luxurygram-xtask-scan-{}-{nanos}",
            std::process::id()
        ));
        let crate_dir = tmp.join("bad_crate");
        std::fs::create_dir_all(crate_dir.join("src")).expect("create bad crate");
        std::fs::write(
            crate_dir.join("Cargo.toml"),
            "[package]\nname = \"bad\"\nversion = \"0.1.0\"\n",
        )
        .expect("write Cargo.toml");
        std::fs::write(crate_dir.join("src").join("lib.rs"), "pub fn ok() {}\n")
            .expect("write lib.rs");

        let report = scan_crates(&tmp).expect("scan temp crates");
        assert_eq!(report.crates_checked, 1, "expected 1 temp crate");
        assert_eq!(
            report.violations.len(),
            2,
            "expected workspace-lints and forbid-unsafe violations: {:?}",
            report.violations
        );

        std::fs::remove_dir_all(&tmp).expect("cleanup temp scan dir");
    }

    #[test]
    fn scanner_allows_single_documented_unsafe_only_in_win_capture_guard() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock after epoch")
            .as_nanos();
        let tmp = std::env::temp_dir().join(format!(
            "luxurygram-xtask-boundary-{}-{nanos}",
            std::process::id()
        ));
        let crate_dir = tmp.join("win-capture-guard");
        std::fs::create_dir_all(crate_dir.join("src")).expect("create boundary crate");
        std::fs::write(
            crate_dir.join("Cargo.toml"),
            "[package]\nname = \"luxurygram-win-capture-guard\"\nversion = \"0.1.0\"\n\n[lints.rust]\nunsafe_op_in_unsafe_fn = \"deny\"\n\n[lints.clippy]\nundocumented_unsafe_blocks = \"deny\"\n",
        )
        .expect("write Cargo.toml");
        std::fs::write(
            crate_dir.join("src").join("lib.rs"),
            "pub fn apply() {\n    // SAFETY: Win32 HWND checked valid.\n    unsafe { }\n}\n",
        )
        .expect("write clean boundary lib.rs");

        let clean_report = scan_crates(&tmp).expect("scan clean boundary crate");
        assert!(
            clean_report.violations.is_empty(),
            "unexpected violations in audited boundary crate: {:?}",
            clean_report.violations
        );

        std::fs::write(
            crate_dir.join("src").join("lib.rs"),
            "pub fn apply() {\n    unsafe { }\n    unsafe { }\n}\n",
        )
        .expect("write violating boundary lib.rs");
        let dirty_report = scan_crates(&tmp).expect("scan dirty boundary crate");
        assert!(
            dirty_report.violations.len() >= 3,
            "must reject missing SAFETY comments and >1 unsafe block: {:?}",
            dirty_report.violations
        );

        std::fs::remove_dir_all(&tmp).expect("cleanup temp boundary dir");
    }

    #[test]
    fn workspace_crates_pass_source_hygiene_scan() {
        let paths = WorkspacePaths::discover().expect("discover workspace");
        let report = scan_crates(&paths.crates_dir).expect("scan crates");
        assert!(
            report.crates_checked >= 10,
            "expected at least 10 workspace crates, checked {}",
            report.crates_checked
        );
        assert!(
            report.violations.is_empty(),
            "workspace hygiene violations detected: {:?}",
            report.violations
        );
    }
}
