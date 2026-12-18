//! 受け口（列をパネルのどこへ入れるか）。
//!
//! 決め（docs/DESIGN.md 10章「列を受け口へ引いて組む」）:
//! - 左の列を升の空いた所へ落とせば、その列に合う見せ方のパネルができる（`for_column`）。
//! - パネルへ落とせば、そのパネルの受け口（項目・色分け・数える値・横）のどれかに入る。
//!   出す受け口は、パネルの形と列の性質から決める（入らない所は出さない。選ばせて失敗させない）。
//! - 受け口の言葉は、落とした後の形を先に言う（「設備ごとに分ける」）。押す前に結果が分かる。

use crate::board::{Panel, View};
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
}

impl Slot {
    /// 受け口の名前（パネルの形で呼び方が変わる）。
    pub fn caption(self, view: View) -> &'static str {
        match (self, view) {
            (Slot::Group, View::Cross) => "行",
            (Slot::Group, _) => "項目",
            (Slot::Split, View::Cross) => "列",
            (Slot::Split, _) => "色分け",
            (Slot::Value, View::Scatter) => "縦",
            (Slot::Value, _) => "数える値",
            (Slot::X, _) => "横",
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
        View::Slicer => v.extend(group_ok.then_some(Slot::Group)),
        View::Table => {}
    }
    v
}

/// 落とした後の形を先に言う言葉。
pub fn words(p: &Panel, slot: Slot, s: &ColumnStat) -> String {
    let c = &s.name;
    match (slot, p.view) {
        (Slot::Group, View::Kpi) => format!("{c}ごとの横棒にする"),
        (Slot::Group, View::Cross) => format!("行を {c} にする"),
        (Slot::Group, View::Slicer) => format!("{c}で絞る札にする"),
        (Slot::Group, _) => format!("{c}ごとに分ける"),
        (Slot::Split, View::Cross) => format!("列を {c} にする"),
        (Slot::Split, View::Scatter) => format!("点を {c} で色分けする"),
        (Slot::Split, _) => format!("{c} で色分けする"),
        (Slot::Value, View::Scatter) => format!("縦を {c} にする"),
        (Slot::Value, _) => format!("{}を数える", measure_for(p, s).label()),
        (Slot::X, _) => format!("横を {c} にする"),
    }
}

/// 受け口へ入れる。
pub fn put(p: &mut Panel, slot: Slot, s: &ColumnStat) {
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
        assert_eq!(slots(&bar, &alloy), vec![Slot::Group, Slot::Split]);
        assert_eq!(slots(&bar, &weight), vec![Slot::Value]);
        assert_eq!(slots(&bar, &when), vec![]);
        assert_eq!(slots(&bar, &lot), vec![Slot::Value]);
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
        put(&mut kpi, Slot::Group, &alloy);
        assert_eq!((kpi.view, kpi.group.as_deref()), (View::Bar, Some("合金")));
        assert_eq!(kpi.measure, Measure::of(Agg::Sum, "重量kg"));
        let mut bar = for_column(2, &stat("設備", Kind::Text, true, false));
        put(&mut bar, Slot::Split, &alloy);
        put(&mut bar, Slot::Value, &weight);
        assert_eq!((bar.group.as_deref(), bar.split.as_deref()), (Some("設備"), Some("合金")));
        assert_eq!(bar.measure, Measure::of(Agg::Sum, "重量kg"));
        // 平均で数えていたら、平均のまま列だけ替える
        bar.measure = Measure::of(Agg::Mean, "板厚mm");
        put(&mut bar, Slot::Value, &weight);
        assert_eq!(bar.measure, Measure::of(Agg::Mean, "重量kg"));
    }
}
