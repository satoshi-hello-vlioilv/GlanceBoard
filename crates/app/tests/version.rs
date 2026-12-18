//! 版の管理の確かめ: 版は Cargo.toml の [workspace.package] の version だけが元。
//! - CHANGELOG.md に、その版の段（「## [版] - 日付」と中身）があるか（Release の説明はこの段から作る）。
//! - 2 つの crate が版を workspace から受け取っているか（画面の版・exe の名前とプロパティ・Release のタグがそろう）。
//! - Cargo.lock も同じ版か（CI は --locked で作るので、上げ忘れると Windows 版が作れない）。

const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");
const WORKSPACE: &str = include_str!("../../../Cargo.toml");
const LOCK: &str = include_str!("../../../Cargo.lock");
const CRATES: [(&str, &str); 2] =
    [("glanceboard", include_str!("../Cargo.toml")), ("glanceboard-core", include_str!("../../core/Cargo.toml"))];

/// [workspace.package] の version（release.yml の取り出しと同じ決まり）。
fn workspace_version() -> Option<&'static str> {
    let part = WORKSPACE.split("[workspace.package]").nth(1)?;
    let part = part.split("\n[").next()?; // \r\n でも「\n[」で切れる
    part.lines().find_map(|l| l.trim().strip_prefix("version")?.trim().strip_prefix('=')).map(|v| v.trim().trim_matches('"'))
}

/// Cargo.lock の、その名前の package の版（行ごとに読む。Windows で取り出すと行の終わりが \r\n になる）。
fn locked_version<'a>(lock: &'a str, name: &str) -> Option<&'a str> {
    let want = format!("name = \"{name}\"");
    let mut lines = lock.lines().map(str::trim);
    lines.find(|l| *l == want)?;
    lines.next()?.strip_prefix("version = ").map(|v| v.trim_matches('"'))
}

#[test]
fn every_place_reads_the_same_version() {
    let v = gb_ui::VERSION;
    assert_eq!(workspace_version(), Some(v), "Cargo.toml の [workspace.package] の version と、画面の版が違います");
    for (name, toml) in CRATES {
        assert!(
            toml.lines().any(|l| l.trim() == "version.workspace = true"),
            "{name} の Cargo.toml は version.workspace = true にしてください"
        );
        assert_eq!(locked_version(LOCK, name), Some(v), "Cargo.lock の {name} が {v} ではありません（cargo build で書き直してください）");
    }
}

/// 「## [版]」の段の題と中身（次の「## [」の手前まで）。release.yml の取り出しと同じ決まり。
fn section<'a>(log: &'a str, version: &str) -> Option<(&'a str, &'a str)> {
    let start = log.find(&format!("\n## [{version}]"))? + 1;
    let (title, body) = log[start..].split_once('\n').unwrap_or((&log[start..], ""));
    let end = body.find("\n## [").unwrap_or(body.len());
    Some((title, body[..end].trim()))
}

#[test]
fn changelog_has_this_version() {
    let v = gb_ui::VERSION;
    let (title, body) = section(CHANGELOG, v).unwrap_or_else(|| panic!("CHANGELOG.md に「## [{v}] - 日付」の段がありません"));
    let date = title.split(" - ").nth(1).unwrap_or("").trim();
    assert!(
        date.len() == 10 && date.chars().enumerate().all(|(i, ch)| if i == 4 || i == 7 { ch == '-' } else { ch.is_ascii_digit() }),
        "「{title}」の日付は 2026-12-18 の形にしてください"
    );
    assert!(body.lines().any(|l| l.trim_start().starts_with("- ")), "[{v}] の段に、何が変わったかが書かれていません");
}

#[test]
fn newest_section_is_this_version() {
    let first = CHANGELOG.lines().find(|l| l.starts_with("## [")).expect("CHANGELOG.md に版の段がありません");
    assert!(first.starts_with(&format!("## [{}]", gb_ui::VERSION)), "いちばん上の段（{first}）が今の版 {} ではありません", gb_ui::VERSION);
}

#[test]
fn label_matches_release_tag_form() {
    assert_eq!(gb_ui::VERSION_LABEL, format!("v{}", gb_ui::VERSION));
}

/// Windows で取り出した形（行の終わりが \r\n）でも読める。
#[test]
fn lock_lines_are_read_whatever_the_line_ends() {
    let lf = LOCK.replace("\r\n", "\n");
    let crlf = lf.replace('\n', "\r\n");
    for lock in [&lf, &crlf] {
        assert_eq!(locked_version(lock, "glanceboard"), Some(gb_ui::VERSION));
    }
}

#[test]
fn section_stops_at_next_version() {
    let log = "# x\n\n## [0.2.0] - 2026-01-02\n- a\n\n## [0.1.0] - 2026-01-01\n- b\n";
    assert_eq!(section(log, "0.2.0"), Some(("## [0.2.0] - 2026-01-02", "- a")));
    assert_eq!(section(log, "0.1.0"), Some(("## [0.1.0] - 2026-01-01", "- b")));
    assert_eq!(section(log, "0.3.0"), None);
}
