//! 色と字の決まり（同じ意味は同じ色。画面のコードに色の値を直書きしない: `rgb(pal::ACC)`）。
//!
//! 色の決め（docs/DESIGN.md「色」）:
//! - 主の色は藍 1 つ（押せる物・選んでいる物・データの棒）。押せる物と飾りを色で混ぜない。
//! - 琥珀は「いま絞っている」印だけ（グラフで押した棒・絞り込みの札）。注意を引く色を 1 つの意味に限る。
//! - 増減は色で良い悪いを言わない（不良が増えたのか出来高が増えたのかで、良し悪しが逆になる）。矢印と符号で言う。
//! - 字は地との明るさの比 4.5 以上（控えの字も）。色だけに頼らず、形（✓・▲・札）でも分かるようにする。

use gpui::{App, Hsla, Pixels, SharedString, px};

/// 色（0xRRGGBB）。
pub mod pal {
    // 地と面
    pub const BG: u32 = 0xf3f5f9;
    pub const PANE: u32 = 0xffffff;
    pub const SURFACE: u32 = 0xf7f8fb;
    pub const LINE: u32 = 0xe1e5ec;
    pub const LINE2: u32 = 0xeef1f5;
    // 字（地 PANE との明るさの比: TXT 17, SUB 7.0, FAINT 5.3。地 BG の上でも 4.5 以上: theme の試験）
    pub const TXT: u32 = 0x161b26;
    pub const SUB: u32 = 0x4a5263;
    pub const FAINT: u32 = 0x626979;
    // 主の色（藍）と、その淡い地・線・押したとき
    pub const ACC: u32 = 0x4338ca;
    pub const ACC_HOVER: u32 = 0x3730a3;
    pub const ACC_SOFT: u32 = 0xeef0ff;
    pub const ACC_LINE: u32 = 0xc9ccf6;
    /// データの棒（主の色より少し明るく。字の藍と並んでも棒が勝ちすぎない）
    pub const DATA: u32 = 0x5b55d6;
    pub const DATA_SOFT: u32 = 0xd9d8f6;
    // 絞っている印（琥珀）
    pub const PICK: u32 = 0xf59e0b;
    pub const PICK_SOFT: u32 = 0xfff6e3;
    pub const PICK_LINE: u32 = 0xf6d38c;
    pub const PICK_INK: u32 = 0x8a4b06;
    /// 色分けの色（6 つまで。藍から始め、寒色と暖色を交互に並べて隣どうしを見分けやすく。
    /// 琥珀〈絞っている印〉と赤〈直してほしい〉は使わない。白の上で 4:1 以上）
    pub const SERIES: [u32; 6] = [DATA, 0xc2417f, 0x0f8b84, 0x9a6232, 0x2b7bbf, 0x5a8a1e];
    /// 数える物の色（色分けしない棒・線・小さな推移）。行の数は藍、列の値（重量・割合など）は列ごとに決まった色。
    /// 同じ物はどのパネルでも同じ色になる（色が意味を持つ: 「藍は件数、青緑は重量」と覚えられる）。v0.11.0 の 11 回目の評価
    /// （どのグラフも藍 1 色で単調）。琥珀・赤・緑（状態の色）は使わない。白の上で 4:1 以上
    pub const METRIC: [u32; 4] = [DATA, 0x0e7c86, 0x2f6fb5, 0xb0527c];
    // 「その他」・空白（灰）
    pub const REST: u32 = 0xb7bdc9;
    // 止まった・直してほしい（赤は文字と線だけ）
    pub const BAD: u32 = 0xb42318;
    pub const BAD_SOFT: u32 = 0xfef1ef;
    pub const BAD_LINE: u32 = 0xf4c7c1;
    // 済んだ・新しい（青緑。アイコンの右下の色）
    pub const OK: u32 = 0x0f766e;
    pub const OK_SOFT: u32 = 0xe6f6f4;
    // ドロップ先
    pub const DROP: u32 = 0xe8f5f3;
    // ようこその面・起動画面の地（アイコンの藍→青緑）
    pub const HERO_A: u32 = 0x3730a3;
    pub const HERO_B: u32 = 0x0f766e;
}

/// 字の大きさ（px）。本文は MD（13px）。11px 未満は使わない。
pub mod fs {
    pub const XS: f32 = 11.5;
    pub const SM: f32 = 12.0;
    pub const MD: f32 = 13.0;
    pub const LG: f32 = 15.0;
    pub const XL: f32 = 18.0;
    /// パネルの大きな数（ひと目で読む数）
    pub const KPI: f32 = 30.0;
}

/// 角の丸み（操作の物は小さく、面は大きく。同じ種類の物は同じ丸み）。
pub const RADIUS: f32 = 6.0;
pub const RADIUS_LG: f32 = 12.0;

/// 浮き（面の重なりの深さ。docs/DESIGN.md 14 章「見た目の決まり」）。
/// 線で囲むより、ごく淡い影で地から浮かせるほうが、面のまとまり（共通の領域）が静かに分かる。深いほど手前。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lift {
    /// 地の上の面（パネル・欄）
    Card,
    /// 指を乗せた面・組んでいる面
    Raised,
    /// 浮いて重なる物（窓・引いている札）
    Float,
}

pub fn lift(l: Lift) -> Vec<gpui::BoxShadow> {
    let ink = |a: f32| alpha(0x101828, a);
    match l {
        Lift::Card => vec![gpui::BoxShadow::new(px(0.), px(1.), ink(0.05)).blur_radius(px(2.))],
        Lift::Raised => vec![
            gpui::BoxShadow::new(px(0.), px(1.), ink(0.06)).blur_radius(px(2.)),
            gpui::BoxShadow::new(px(0.), px(4.), ink(0.08)).blur_radius(px(12.)),
        ],
        Lift::Float => vec![
            gpui::BoxShadow::new(px(0.), px(2.), ink(0.08)).blur_radius(px(4.)),
            gpui::BoxShadow::new(px(0.), px(12.), ink(0.14)).blur_radius(px(28.)),
        ],
    }
}

/// 画面の字体（Windows は Yu Gothic UI。ほかの OS は `GB_UI_FONT` か Noto Sans CJK JP）。
pub fn ui_font() -> SharedString {
    if cfg!(windows) { "Yu Gothic UI".into() } else { std::env::var("GB_UI_FONT").unwrap_or_else(|_| "Noto Sans CJK JP".into()).into() }
}

/// 数の字（v0.10.0 から、等幅の字体をやめ、本文と同じ字体で数字の幅だけそろえる〈tabular figures〉）。
/// 字体が 2 つ混ざると古く見え、桁は数字の幅がそろえば右寄せでそろう。
pub trait Nums: gpui::Styled + Sized {
    fn nums(self) -> Self {
        self.font_features(gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])))
    }
}

impl<T: gpui::Styled> Nums for T {}

pub fn c(v: u32) -> Hsla {
    gpui::rgb(v).into()
}

/// 色 base を白地に a の濃さで塗った升に載せる字の色（白か本文の色の、見分けやすい方。WCAG の明るさの比で選ぶ）。
/// 濃さの境を決め打ちにすると、色によっては薄い升に白い字が載って読めない（v0.9.0 の評価）。
pub fn ink_over(base: u32, a: f32) -> u32 {
    fn lum(rgb: [f32; 3]) -> f32 {
        let f = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(rgb[0]) + 0.7152 * f(rgb[1]) + 0.0722 * f(rgb[2])
    }
    let ch = |v: u32, k: u32| ((v >> k) & 0xff) as f32 / 255.0;
    let a = a.clamp(0.0, 1.0);
    let bg = [16, 8, 0].map(|k| 1.0 - a + a * ch(base, k));
    let ratio = |x: f32, y: f32| (x.max(y) + 0.05) / (x.min(y) + 0.05);
    let l = lum(bg);
    let white = ratio(l, 1.0);
    let dark = ratio(l, lum([16, 8, 0].map(|k| ch(pal::TXT, k))));
    if white > dark { pal::PANE } else { pal::TXT }
}

/// 色に透けを付ける。
pub fn alpha(v: u32, a: f32) -> Hsla {
    let mut h = c(v);
    h.a = a;
    h
}

/// 部品集（gpui-component）の色と字を、この決まりに合わせる。
pub fn apply(cx: &mut App) {
    use gpui_component::theme::Theme;
    let t = Theme::global_mut(cx);
    t.font_family = ui_font();
    t.font_size = px(fs::MD);
    t.mono_font_family = if cfg!(windows) { "Consolas".into() } else { "DejaVu Sans Mono".into() };
    t.mono_font_size = px(fs::SM);
    t.radius = px(RADIUS);
    t.radius_lg = px(RADIUS_LG);
    t.shadow = false;
    t.colors.background = c(pal::PANE);
    t.colors.foreground = c(pal::TXT);
    t.colors.border = c(pal::LINE);
    t.colors.input = c(pal::LINE);
    t.colors.primary = c(pal::ACC);
    t.colors.primary_hover = c(pal::ACC_HOVER);
    t.colors.primary_foreground = c(pal::PANE);
    t.colors.ring = c(pal::ACC);
    t.colors.muted = c(pal::SURFACE);
    t.colors.muted_foreground = c(pal::SUB);
    t.colors.accent = c(pal::ACC_SOFT);
    t.colors.accent_foreground = c(pal::ACC);
    t.colors.selection = c(pal::ACC_LINE);
    t.colors.list_active = c(pal::ACC_SOFT);
    t.colors.popover = c(pal::PANE);
    t.colors.popover_foreground = c(pal::TXT);
    t.colors.secondary = c(pal::PANE);
    t.colors.secondary_foreground = c(pal::TXT);
}

/// px の短い書き方（画面のコードで `u(8.)`）。
pub fn u(v: f32) -> Pixels {
    px(v)
}

/// 数える物（Measure）の色。行の数は藍。列の値は列の名前から決まる色（同じ列はいつも同じ色）。
pub fn measure_ink(m: &gb_core::query::Measure) -> u32 {
    match m.column.as_deref() {
        None => pal::DATA,
        Some(col) => {
            // 名前の字から決める（並びや増減で色が変わらない）
            let h = col.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
            pal::METRIC[1 + (h as usize % (pal::METRIC.len() - 1))]
        }
    }
}

/// 色を白へ寄せた淡い色（選んでいない棒など）。
pub fn soft(rgb: u32) -> gpui::Hsla {
    alpha(rgb, 0.25)
}

#[cfg(test)]
mod tests {
    use super::pal::*;

    /// WCAG のコントラスト比（相対輝度から）。
    fn ratio(a: u32, b: u32) -> f32 {
        let lum = |v: u32| {
            let ch = |s: u32| {
                let c = s as f32 / 255.0;
                if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch((v >> 16) & 0xff) + 0.7152 * ch((v >> 8) & 0xff) + 0.0722 * ch(v & 0xff)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// 文字と地の組はすべて 4.5:1 以上（小さい字でも読める）。データの色は地に対して 3:1 以上（形として見分けられる）。
    #[test]
    fn text_is_readable_on_every_ground() {
        let text = [
            ("本文/白", TXT, PANE),
            ("本文/地", TXT, BG),
            ("補足/白", SUB, PANE),
            ("補足/地", SUB, BG),
            ("控え/白", FAINT, PANE),
            ("控え/地", FAINT, BG),
            ("控え/面", FAINT, SURFACE),
            ("主ボタン", PANE, ACC),
            ("選んだ段", ACC, ACC_SOFT),
            ("絞り込み", PICK_INK, PICK_SOFT),
            ("誤り", BAD, BAD_SOFT),
            ("済み", OK, OK_SOFT),
            ("知らせ", PANE, TXT),
            ("知らせ（誤り）", PANE, BAD),
            ("起動画面", PANE, HERO_A),
            ("起動画面（右下）", PANE, HERO_B),
        ];
        let bad: Vec<String> =
            text.iter().filter(|(_, f, b)| ratio(*f, *b) < 4.5).map(|(n, f, b)| format!("{n} {:.2}", ratio(*f, *b))).collect();
        assert!(bad.is_empty(), "読みにくい文字: {bad:?}");
        for (n, f) in [("データ", DATA), ("選んだ値", PICK)] {
            assert!(ratio(f, PANE) >= 2.0, "{n} が白の上で薄すぎます: {:.2}", ratio(f, PANE));
        }
        assert!(ratio(DATA, PANE) >= 3.0, "データの色は 3:1 以上");
        for (i, &f) in SERIES.iter().enumerate() {
            assert!(ratio(f, PANE) >= 4.0, "色分けの {i} 番目が白の上で薄い: {:.2}", ratio(f, PANE));
            assert!(f != PICK && f != BAD, "色分けに琥珀・赤は使わない");
        }
    }
}

#[cfg(test)]
mod ink_tests {
    use super::*;

    /// 薄い升は本文の色、濃い升は白（間で切り替わり、薄い升に白い字は載らない）。
    #[test]
    fn text_over_heat_cells_stays_readable() {
        assert_eq!(ink_over(pal::DATA, 0.1), pal::TXT);
        assert_eq!(ink_over(pal::DATA, 0.4), pal::TXT);
        assert_eq!(ink_over(pal::DATA, 0.95), pal::PANE);
        // 濃さを上げると、一度だけ白に替わる
        let flips = (0..=20).map(|i| ink_over(pal::DATA, i as f32 / 20.0)).collect::<Vec<_>>().windows(2).filter(|w| w[0] != w[1]).count();
        assert_eq!(flips, 1);
    }
}
