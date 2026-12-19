//! 受け口（列をパネルのどこへ入れるか）。
//!
//! 決め（docs/DESIGN.md 10章「列を受け口へ引いて組む」）:
//! - 左の列を升の空いた所へ落とせば、その列に合う見せ方のパネルができる（`for_column`）。
//! - パネルへ落とせば、そのパネルの受け口（項目・色分け・数える値・横）のどれかに入る。
//!   出す受け口は、パネルの形と列の性質から決める（入らない所は出さない。選ばせて失敗させない）。
//! - 受け口の言葉は、落とした後の形を先に言う（「設備ごとに分ける」）。押す前に結果が分かる。

use crate::board::{LAYERS_MAX, Layer, Panel, View};
use crate::profile::ColumnStat;
use crate::query::{Agg, Measure};
use crate::table::Kind;

/// パネルの受け口。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// 項目（横棒の行・クロス集計の行・スライサーの値。数字のパネルは横棒になる）
    Group,
    /// 色分け（棒・推移・散布図の色。クロス集計の列）
    Split,
    /// 数える値（散布図では縦）
    Value,
    /// 散布図の横
    X,
    /// 横棒を、行 × 列の表（クロス集計）にする（2 つめの項目を列へ）
    Across,
    /// ガントチャートの開始・終了の日時
    Start,
    End,
    /// ガントチャートの棒に書く字
    Label,
    /// 明細の列を足す
    Columns,
    /// 複合グラフに線を重ねる（推移・横棒へ落とすと、複合グラフになる）
    Overlay,
}

impl Slot {
    /// 受け口の名前（パネルの形で呼び方が変わる）。
    pub fn caption(self, view: View) -> &'static str {
        match (self, view) {
            (Slot::Group, View::Cross | View::Gantt) => "行",
            (Slot::Group, View::Combo) => "横",
            (Slot::Split, View::Combo) => "積み上げ",
            (Slot::Value, View::Combo) => "棒",
            (Slot::Group, _) => "項目",
            (Slot::Split, View::Cross) => "列",
            (Slot::Split, _) => "色分け",
            (Slot::Value, View::Scatter) => "縦",
            (Slot::Value, _) => "数える値",
            (Slot::X, View::Hist) => "値の列",
            (Slot::X, _) => "横",
            (Slot::Across, _) => "列（表にする）",
            (Slot::Start, _) => "開始",
            (Slot::End, _) => "終了",
            (Slot::Label, _) => "棒の字",
            (Slot::Columns, _) => "列",
            (Slot::Overlay, _) => "重ねる線",
        }
    }
}

/// 項目（行の見出し）に向く列か。日時・番号らしい列は向かない。
fn groupable(s: &ColumnStat) -> bool {
    s.kind != Kind::Time && !s.identifier && (s.categorical || matches!(s.kind, Kind::Text | Kind::Bool))
}

/// 数えられる列か（数・はい/いいえ・番号らしい列）。
fn countable(s: &ColumnStat) -> bool {
    s.kind.is_numeric() || s.kind == Kind::Bool || s.identifier
}

/// 点の位置にできる列か（散布図の縦・横）。
fn plottable(s: &ColumnStat) -> bool {
    s.kind.is_numeric() && !s.identifier
}

/// 列を受け口の値へ入れたときの数え方。今の数え方が使えるなら残す。
fn measure_for(p: &Panel, s: &ColumnStat) -> Measure {
    let agg = if s.kind == Kind::Bool {
        Agg::Mean
    } else if s.identifier || !s.kind.is_numeric() {
        Agg::Distinct
    } else if p.measure.agg.needs_column() && p.measure.agg != Agg::Distinct {
        p.measure.agg
    } else if matches!(p.view, View::Line | View::Scatter) {
        Agg::Mean
    } else {
        Agg::Sum
    };
    Measure::of(agg, &s.name)
}

/// 線として重ねるときの数え方（線は率・平均を見せることが多い。はい/いいえは割合、数は平均、番号は種類の数）。
fn line_measure(s: &ColumnStat) -> Measure {
    let agg = if s.identifier || !(s.kind.is_numeric() || s.kind == Kind::Bool) { Agg::Distinct } else { Agg::Mean };
    Measure::of(agg, &s.name)
}

/// 列だけからパネルを作る（左の「＋」・升の空いた所へ落とした時）。
pub fn for_column(id: u64, s: &ColumnStat) -> Panel {
    match s.kind {
        Kind::Time => {
            let mut p = Panel::new(id, View::Column, Measure::count());
            p.bucket = None;
            p
        }
        Kind::Bool => Panel::new(id, View::Kpi, Measure::of(Agg::Mean, &s.name)),
        _ if s.identifier => Panel::new(id, View::Kpi, Measure::of(Agg::Distinct, &s.name)),
        k if k.is_numeric() && !s.categorical => Panel::new(id, View::Kpi, Measure::of(Agg::Sum, &s.name)),
        _ => {
            let mut p = Panel::new(id, View::Bar, Measure::count());
            p.group = Some(s.name.clone());
            p
        }
    }
}

/// このパネルが、この列を受けられる受け口（上から見せる順）。入れても変わらない所は出さない。
pub fn slots(p: &Panel, s: &ColumnStat) -> Vec<Slot> {
    let name = Some(s.name.as_str());
    let (group, split, x) = (p.group.as_deref(), p.split.as_deref(), p.x.as_deref());
    let group_ok = groupable(s) && group != name && split != name;
    let split_ok = groupable(s) && p.view.can_split() && split != name && group != name;
    let value_ok = countable(s) && p.measure != measure_for(p, s);
    let mut v = vec![];
    match p.view {
        View::Kpi => {
            v.extend(value_ok.then_some(Slot::Value));
            v.extend(group_ok.then_some(Slot::Group));
        }
        View::Bar | View::Cross => {
            v.extend(group_ok.then_some(Slot::Group));
            v.extend(split_ok.then_some(Slot::Split));
            v.extend(value_ok.then_some(Slot::Value));
        }
        View::Column | View::Line => {
            v.extend(split_ok.then_some(Slot::Split));
            v.extend(value_ok.then_some(Slot::Value));
        }
        View::Scatter => {
            v.extend((plottable(s) || s.kind == Kind::Time).then_some(Slot::X).filter(|_| x != name));
            v.extend((plottable(s) && p.measure.column.as_deref() != name).then_some(Slot::Value));
            v.extend(split_ok.then_some(Slot::Split));
        }
        View::Hist => v.extend((plottable(s) && x != name).then_some(Slot::X)),
        View::Slicer => v.extend(group_ok.then_some(Slot::Group)),
        View::Table => v.extend((!p.columns.contains(&s.name)).then_some(Slot::Columns)),
        View::Combo => {
            v.extend(group_ok.then_some(Slot::Group));
            v.extend(split_ok.then_some(Slot::Split));
            v.extend(value_ok.then_some(Slot::Value));
        }
        View::Gantt => {
            let time = s.kind == Kind::Time;
            v.extend((time && p.start.as_deref() != name).then_some(Slot::Start));
            v.extend((time && p.end.as_deref() != name).then_some(Slot::End));
            v.extend(group_ok.then_some(Slot::Group));
            v.extend(split_ok.then_some(Slot::Split));
            v.extend((!time && p.label.as_deref() != name).then_some(Slot::Label));
        }
    }
    // 推移・横棒・複合グラフへ数えられる列: 線として重ねる（複合グラフになる）
    let overlay = countable(s)
        && p.layers.len() < LAYERS_MAX
        && !p.layers.iter().any(|l| l.measure == line_measure(s))
        && (matches!(p.view, View::Column | View::Line | View::Combo) || (p.view == View::Bar && p.group.is_some()));
    v.extend(overlay.then_some(Slot::Overlay));
    // 横棒へ 2 つめの項目: 色分けのほかに、行 × 列の表にもできる
    if p.view == View::Bar && split_ok && p.group.is_some() {
        let at = v.iter().position(|s| *s == Slot::Split).map_or(v.len(), |i| i + 1);
        v.insert(at, Slot::Across);
    }
    v
}

/// 落とした後の形を先に言う言葉。
pub fn words(p: &Panel, slot: Slot, s: &ColumnStat) -> String {
    let c = &s.name;
    match (slot, p.view) {
        (Slot::Group, View::Combo) => format!("横を {c} にする"),
        (Slot::Split, View::Combo) => format!("棒を {c} で積み上げる"),
        (Slot::Value, View::Combo) => format!("棒を {} にする", measure_for(p, s).label()),
        (Slot::Group, View::Kpi) => format!("{c}ごとの横棒にする"),
        (Slot::Group, View::Cross) => format!("行を {c} にする"),
        (Slot::Group, View::Slicer) => format!("{c}で絞る札にする"),
        (Slot::Group, View::Gantt) => format!("{c}ごとの行に並べる"),
        (Slot::Group, _) => format!("{c}ごとに分ける"),
        (Slot::Split, View::Cross) => format!("列を {c} にする"),
        (Slot::Split, View::Scatter) => format!("点を {c} で色分けする"),
        (Slot::Split, _) => format!("{c} で色分けする"),
        (Slot::Value, View::Scatter) => format!("縦を {c} にする"),
        (Slot::Value, _) => format!("{}を数える", measure_for(p, s).label()),
        (Slot::X, View::Hist) => format!("{c}の分布にする"),
        (Slot::X, _) => format!("横を {c} にする"),
        (Slot::Across, _) => format!("{} × {c} の表にする", p.group.as_deref().unwrap_or_default()),
        (Slot::Start, _) => format!("開始を {c} にする"),
        (Slot::End, _) => format!("終了を {c} にする"),
        (Slot::Label, _) => format!("棒に {c} を書く"),
        (Slot::Columns, _) => format!("明細に {c} の列を足す"),
        (Slot::Overlay, View::Combo) => format!("{} の線を重ねる", line_measure(s).label()),
        (Slot::Overlay, _) => format!("{} の線を重ねる（複合グラフに）", line_measure(s).label()),
    }
}

/// 受け口へ入れる。shown は明細が今見せている列（列を足すとき、見せていた列を残す）。
pub fn put(p: &mut Panel, slot: Slot, s: &ColumnStat, shown: &[String]) {
    let c = Some(s.name.clone());
    match slot {
        Slot::Group => {
            if p.view == View::Kpi {
                p.view = View::Bar;
            }
            p.group = c;
        }
        Slot::Split => p.split = c,
        Slot::Value => p.measure = measure_for(p, s),
        Slot::X => p.x = c,
        Slot::Across => {
            p.view = View::Cross;
            p.split = c;
        }
        Slot::Start => p.start = c,
        Slot::End => p.end = c,
        Slot::Label => p.label = c,
        Slot::Overlay => {
            if p.view != View::Combo {
                if matches!(p.view, View::Column | View::Line) {
                    p.group = None;
                }
                p.view = View::Combo;
                let (w, h) = View::Combo.min_size();
                p.at = p.at.map(|r| crate::layout::Rect { w: r.w.max(w), h: r.h.max(h), ..r });
            }
            if p.layers.len() < LAYERS_MAX {
                p.layers.push(Layer::new(line_measure(s)));
            }
        }
        Slot::Columns => {
            if p.columns.is_empty() {
                p.columns = shown.to_vec();
            }
            if !p.columns.contains(&s.name) {
                p.columns.push(s.name.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(name: &str, kind: Kind, categorical: bool, identifier: bool) -> ColumnStat {
        ColumnStat {
            name: name.into(),
            kind,
            nulls: 0,
            distinct: if categorical { 8 } else { 900 },
            distinct_capped: false,
            min: None,
            max: None,
            top: vec![],
            categorical,
            identifier,
        }
    }

    #[test]
    fn a_column_alone_picks_the_view_that_fits_it() {
        assert_eq!(for_column(1, &stat("日時", Kind::Time, false, false)).view, View::Column);
        assert_eq!(for_column(1, &stat("重量kg", Kind::Float, false, false)).measure, Measure::of(Agg::Sum, "重量kg"));
        assert_eq!(for_column(1, &stat("ロット番号", Kind::Text, false, true)).measure.agg, Agg::Distinct);
        let p = for_column(1, &stat("設備", Kind::Text, true, false));
        assert_eq!((p.view, p.group.as_deref()), (View::Bar, Some("設備")));
    }

    #[test]
    fn a_panel_offers_only_the_slots_that_change_it() {
        let eq = stat("設備", Kind::Text, true, false);
        let alloy = stat("合金", Kind::Text, true, false);
        let weight = stat("重量kg", Kind::Float, false, false);
        let when = stat("日時", Kind::Time, false, false);
        let lot = stat("ロット番号", Kind::Text, false, true);
        let bar = for_column(1, &eq);
        // 同じ列は、項目にも色分けにも出さない
        assert_eq!(slots(&bar, &eq), vec![]);
        assert_eq!(slots(&bar, &alloy), vec![Slot::Group, Slot::Split, Slot::Across]);
        assert_eq!(slots(&bar, &weight), vec![Slot::Value, Slot::Overlay]);
        assert_eq!(slots(&bar, &when), vec![]);
        assert_eq!(slots(&bar, &lot), vec![Slot::Value, Slot::Overlay]);
        assert_eq!(words(&bar, Slot::Value, &weight), "重量kg の合計を数える");
        let mut sc = Panel::new(2, View::Scatter, Measure::of(Agg::Mean, "重量kg"));
        sc.x = Some("板厚mm".into());
        assert_eq!(slots(&sc, &when), vec![Slot::X]);
        assert_eq!(slots(&sc, &alloy), vec![Slot::Split]);
        assert_eq!(slots(&sc, &weight), vec![Slot::X]);
    }

    #[test]
    fn putting_a_column_changes_only_its_slot() {
        let alloy = stat("合金", Kind::Text, true, false);
        let weight = stat("重量kg", Kind::Float, false, false);
        let mut kpi = for_column(1, &weight);
        put(&mut kpi, Slot::Group, &alloy, &[]);
        assert_eq!((kpi.view, kpi.group.as_deref()), (View::Bar, Some("合金")));
        assert_eq!(kpi.measure, Measure::of(Agg::Sum, "重量kg"));
        let mut bar = for_column(2, &stat("設備", Kind::Text, true, false));
        put(&mut bar, Slot::Split, &alloy, &[]);
        put(&mut bar, Slot::Value, &weight, &[]);
        assert_eq!((bar.group.as_deref(), bar.split.as_deref()), (Some("設備"), Some("合金")));
        assert_eq!(bar.measure, Measure::of(Agg::Sum, "重量kg"));
        // 平均で数えていたら、平均のまま列だけ替える
        bar.measure = Measure::of(Agg::Mean, "板厚mm");
        put(&mut bar, Slot::Value, &weight, &[]);
        assert_eq!(bar.measure, Measure::of(Agg::Mean, "重量kg"));
    }

    /// 2 軸: 横棒へ 2 つめの項目を落とすと、行 × 列の表にもできる。明細へ落とすと列が足される（見せていた列は残る）。
    #[test]
    fn a_second_axis_and_table_columns_can_be_dropped_in() {
        let (eq, alloy) = (stat("設備", Kind::Text, true, false), stat("合金", Kind::Text, true, false));
        let mut bar = for_column(1, &eq);
        assert_eq!(words(&bar, Slot::Across, &alloy), "設備 × 合金 の表にする");
        put(&mut bar, Slot::Across, &alloy, &[]);
        assert_eq!((bar.view, bar.group.as_deref(), bar.split.as_deref()), (View::Cross, Some("設備"), Some("合金")));
        let mut table = Panel::new(2, View::Table, Measure::count());
        let shown = vec!["ロット番号".to_string(), "設備".to_string()];
        assert_eq!(slots(&table, &alloy), vec![Slot::Columns]);
        put(&mut table, Slot::Columns, &alloy, &shown);
        assert_eq!(table.columns, vec!["ロット番号", "設備", "合金"]);
        assert_eq!(slots(&table, &alloy), vec![], "もう見せている列は出さない");
    }

    /// ガントチャート: 日時の列は開始・終了へ、項目は行・色分けへ、番号は棒の字へ。
    #[test]
    fn a_gantt_takes_times_lanes_and_labels() {
        let when = stat("開始日時", Kind::Time, false, false);
        let eq = stat("設備", Kind::Text, true, false);
        let lot = stat("ロット番号", Kind::Text, false, true);
        let mut g = Panel::new(1, View::Gantt, Measure::count());
        assert_eq!(slots(&g, &when), vec![Slot::Start, Slot::End]);
        assert_eq!(slots(&g, &eq), vec![Slot::Group, Slot::Split, Slot::Label]);
        assert_eq!(slots(&g, &lot), vec![Slot::Label]);
        put(&mut g, Slot::Start, &when, &[]);
        assert_eq!(slots(&g, &when), vec![Slot::End], "もう開始に入れた列は開始に出さない");
        assert_eq!(Slot::Group.caption(View::Gantt), "行");
        assert_eq!(words(&g, Slot::Group, &eq), "設備ごとの行に並べる");
    }

    /// 複合グラフ: 推移・横棒へ数えられる列を落とすと「線を重ねる」が出て、複合グラフになる。
    /// 棒は数える値・積み上げは色分け・横は項目。線は 3 本まで、同じ線は 2 度出さない。
    #[test]
    fn a_measure_dropped_on_a_chart_becomes_an_overlaid_line() {
        let ok = stat("良品", Kind::Bool, false, false);
        let alloy = stat("合金", Kind::Text, true, false);
        let thick = stat("板厚mm", Kind::Float, false, false);
        let mut col = Panel::new(1, View::Column, Measure::count());
        col.split = Some("合金".into());
        assert_eq!(slots(&col, &ok), vec![Slot::Split, Slot::Value, Slot::Overlay]);
        assert_eq!(words(&col, Slot::Overlay, &ok), format!("{} の線を重ねる（複合グラフに）", Measure::of(Agg::Mean, "良品").label()));
        put(&mut col, Slot::Overlay, &ok, &[]);
        assert_eq!((col.view, col.split.as_deref(), col.layers.len()), (View::Combo, Some("合金"), 1));
        assert_eq!(col.layers[0].measure, Measure::of(Agg::Mean, "良品"));
        assert!(!slots(&col, &ok).contains(&Slot::Overlay), "同じ線は 2 度出さない");
        assert_eq!(slots(&col, &alloy), vec![], "積み上げに使っている列は、ほかの受け口に出さない");
        let eq = stat("設備", Kind::Text, true, false);
        assert_eq!(slots(&col, &eq), vec![Slot::Group, Slot::Split]);
        assert_eq!(Slot::Split.caption(View::Combo), "積み上げ");
        assert_eq!(words(&col, Slot::Group, &eq), "横を 設備 にする");
        assert_eq!(words(&col, Slot::Split, &eq), "棒を 設備 で積み上げる");
        put(&mut col, Slot::Overlay, &thick, &[]);
        put(&mut col, Slot::Overlay, &stat("幅mm", Kind::Float, false, false), &[]);
        assert_eq!(col.layers.len(), LAYERS_MAX);
        assert!(!slots(&col, &stat("重量kg", Kind::Float, false, false)).contains(&Slot::Overlay), "線は 3 本まで");
        // 横棒（項目）へ落とすと、項目を横にした複合グラフ
        let mut bar = for_column(2, &stat("不良区分", Kind::Text, true, false));
        put(&mut bar, Slot::Overlay, &thick, &[]);
        assert_eq!((bar.view, bar.group.as_deref()), (View::Combo, Some("不良区分")));
        assert_eq!(bar.title(), "不良区分ごとの件数と板厚mm の平均");
    }

    /// 棒と線の入れ替え: 棒で数えていた物が線に、線の物が棒になる。累積比率の線は入れ替えない（棒にすると意味が変わる）。
    /// はい/いいえの平均の線は「◯◯の割合」と呼ぶ。
    #[test]
    fn bars_and_the_first_line_can_trade_places() {
        use crate::board::{Accum, Side};
        let mut c = Panel::new(1, View::Combo, Measure::count());
        c.layers = vec![Layer { side: Side::Right, ..Layer::new(Measure::of(Agg::Sum, "重量kg")) }];
        assert!(c.swap_combo());
        assert_eq!(
            (c.measure.clone(), c.layers[0].measure.clone(), c.layers[0].side),
            (Measure::of(Agg::Sum, "重量kg"), Measure::count(), Side::Auto)
        );
        c.layers[0].accum = Accum::Share;
        assert!(!c.swap_combo(), "累積比率の線は棒にしない");
        let mut ok = Panel::new(2, View::Combo, Measure::count());
        ok.layers = vec![Layer::new(Measure::of(Agg::Mean, "良品"))];
        assert_eq!(ok.title_with(&|c| c == "良品"), "件数と良品の割合の推移");
        assert_eq!(ok.title(), "件数と良品 の平均の推移", "表を知らないときは数え方の言葉のまま");
    }
}
