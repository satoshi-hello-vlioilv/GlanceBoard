//! 版の管理の確かめ: Cargo.toml の版に、CHANGELOG.md の段（「## [版] - 日付」と中身）があるか。
//! Release の説明はこの段から作るので、版を上げて書き忘れるとここで落ちる。

const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");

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

#[test]
fn section_stops_at_next_version() {
    let log = "# x\n\n## [0.2.0] - 2026-01-02\n- a\n\n## [0.1.0] - 2026-01-01\n- b\n";
    assert_eq!(section(log, "0.2.0"), Some(("## [0.2.0] - 2026-01-02", "- a")));
    assert_eq!(section(log, "0.1.0"), Some(("## [0.1.0] - 2026-01-01", "- b")));
    assert_eq!(section(log, "0.3.0"), None);
}
