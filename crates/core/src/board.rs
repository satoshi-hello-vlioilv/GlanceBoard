//! ボード（1 つの表を見る、パネルの集まり）とパネルの定義。保存するのはこの形（JSON）。
//!
//! 考えさせないための決め:
//! - 日時の列はボードに 1 つ（期間・推移のグラフ・前の期間との比べはすべてこの列）。パネルごとに選ばせない。
//! - 期間は「データの最新から」数える。古いファイルを開いても、空のボードにならない。
//! - パネルは自分の置き場所（24 列の升の列・段・幅・高さ）を持つ。動かした物以外は動かない（layout.rs）。
//!   size は「最初の大きさ」（12 列の升の単位）。置き場所が無いパネル（古いボード・足したばかり）は settle で置く。

use crate::layout::{self, Rect};
use crate::query::{Filter, Measure};
use crate::time::{Bucket, DAY};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// どのファイルのどの表か。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceRef {
    pub path: PathBuf,
    pub table: String,
}

impl SourceRef {
    /// 札に書く名前（「作業実績 · line.sqlite3」）。
    pub fn label(&self) -> String {
        let file = self.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        if crate::load::stem(&self.path) == self.table { file } else { format!("{} · {file}", self.table) }
    }
}

/// 見る期間（データの最新の日を終わりに数える）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Period {
    All,
    Last { days: u32 },
    Range { from: i64, to: i64 },
}

impl Period {
    /// 期間を選ぶ札（よく使う物だけ。ほかは「期間を決める」から）。
    pub const PRESETS: [Period; 5] =
        [Period::Last { days: 1 }, Period::Last { days: 7 }, Period::Last { days: 30 }, Period::Last { days: 90 }, Period::All];

    pub fn label(&self) -> String {
        match self {
            Period::All => "全期間".into(),
            Period::Last { days: 1 } => "最新の日".into(),
            Period::Last { days } => format!("直近 {days} 日"),
            Period::Range { from, to } => format!("{}〜{}", crate::time::format(*from), crate::time::format(*to - 1)),
        }
    }

    /// 範囲（from を含み to を含まない）。latest はデータの最新の時刻。全期間は None。
    pub fn range(&self, latest: Option<i64>) -> Option<(i64, i64)> {
        match self {
            Period::All => None,
            Period::Last { days } => {
                let end = Bucket::Day.floor(latest?) + DAY;
                Some((end - *days as i64 * DAY, end))
            }
            Period::Range { from, to } => Some((*from, *to)),
        }
    }

    /// 同じ長さの、すぐ前の期間（前と比べる札）。
    /// データが期間の終わりより手前で終わっている（最新の日がまだ途中）なら、前の期間も同じ所までにそろえる。
    /// そろえないと、前の期間だけ丸ごと数えることになり、どの数も下がって見える。
    pub fn previous(&self, latest: Option<i64>) -> Option<(i64, i64)> {
        let (a, z) = self.range(latest)?;
        let len = z - a;
        let end = latest.map_or(z, |l| (l + 1).clamp(a, z));
        Some((a - len, end - len))
    }
}

/// パネルの見せ方。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// 大きな数字（前の期間との比べ・小さな推移）
    Kpi,
    /// 項目ごとの横棒（多い順）
    Bar,
    /// 時の流れの縦棒
    Column,
    /// 時の流れの折れ線
    Line,
    /// 明細の表
    Table,
}

impl View {
    pub const ALL: [View; 5] = [View::Kpi, View::Bar, View::Column, View::Line, View::Table];

    pub fn label(self) -> &'static str {
        match self {
            View::Kpi => "数字",
            View::Bar => "項目の比べ",
            View::Column => "推移（棒）",
            View::Line => "推移（線）",
            View::Table => "明細",
        }
    }

    /// 何に向くか（組む窓の説明。選ぶ前に分かるように）。
    pub fn hint(self) -> &'static str {
        match self {
            View::Kpi => "1 つの数を大きく。前の期間と比べる",
            View::Bar => "設備・区分などの項目を、多い順に比べる",
            View::Column => "日・週・月ごとの量の移り変わり",
            View::Line => "平均・率などの移り変わり",
            View::Table => "行そのものを、新しい順に見る",
        }
    }

    /// 日時の列が要るか。
    pub fn needs_time(self) -> bool {
        matches!(self, View::Column | View::Line)
    }

    /// これより小さくすると中身が読めない大きさ（24 列の升の列・段）。
    pub fn min_size(self) -> (u8, u16) {
        match self {
            View::Kpi => (4, 4),
            View::Bar => (5, 5),
            View::Column | View::Line => (6, 5),
            View::Table => (8, 6),
        }
    }

    /// 新しく作るときの大きさ（幅は 12 列のうち・高さは段）。
    pub fn default_size(self) -> Size {
        match self {
            View::Kpi => Size { w: 3, h: 1 },
            View::Bar => Size { w: 4, h: 2 },
            View::Column | View::Line => Size { w: 8, h: 2 },
            View::Table => Size { w: 12, h: 3 },
        }
    }
}

/// パネルの最初の大きさ（12 列の升の幅・146px の段の高さ。置き場所を決める元）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Size {
    pub w: u8,
    pub h: u8,
}

/// パネル 1 つ。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Panel {
    pub id: u64,
    /// 空なら、数え方から自動で付ける
    #[serde(default)]
    pub title: String,
    pub view: View,
    pub measure: Measure,
    /// 項目の列（横棒）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// 時の区切り（推移。None は期間の長さから自動）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<Bucket>,
    /// 横棒の本数
    #[serde(default = "default_top")]
    pub top: usize,
    /// 明細に出す列（空なら左から 8 列）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    /// このパネルだけの絞り込み
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    pub size: Size,
    /// 升の上の置き場所（無ければ settle で決める）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Rect>,
}

fn default_top() -> usize {
    10
}

impl Panel {
    pub fn new(id: u64, view: View, measure: Measure) -> Self {
        Panel {
            id,
            title: String::new(),
            view,
            measure,
            group: None,
            bucket: None,
            top: default_top(),
            columns: vec![],
            filters: vec![],
            size: view.default_size(),
            at: None,
        }
    }

    /// 見出し（決めていなければ、何を数えたかの言葉）。
    pub fn title(&self) -> String {
        if !self.title.trim().is_empty() {
            return self.title.clone();
        }
        let m = self.measure.label();
        match self.view {
            View::Kpi => m,
            View::Bar => match &self.group {
                Some(g) => format!("{g}ごとの{m}"),
                None => m,
            },
            View::Column | View::Line => format!("{m}の推移"),
            View::Table => "明細".into(),
        }
    }
}

/// ボード 1 つ。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Board {
    pub id: String,
    pub name: String,
    pub source: SourceRef,
    /// 組み合わせた表（横につなぐ・縦につなぐ）。元の表にこの順で当てる
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<crate::combine::Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_column: Option<String>,
    pub period: Period,
    /// ボード全体の絞り込み（スライサー・グラフを押して絞った物）
    #[serde(default)]
    pub slicers: Vec<Filter>,
    pub panels: Vec<Panel>,
}

impl Board {
    pub fn next_panel_id(&self) -> u64 {
        self.panels.iter().map(|p| p.id).max().unwrap_or(0) + 1
    }

    pub fn panel(&self, id: u64) -> Option<&Panel> {
        self.panels.iter().find(|p| p.id == id)
    }

    pub fn panel_mut(&mut self, id: u64) -> Option<&mut Panel> {
        self.panels.iter_mut().find(|p| p.id == id)
    }

    /// 置き場所の無いパネルに置き場所を決め、上へ寄せる（ボードを変えたら毎回）。
    /// どれも置き場所を持たない（古いボード・作ったばかり）なら、並びの順に詰めた形をそのまま移す。
    pub fn settle(&mut self) {
        if self.panels.iter().all(|p| p.at.is_none()) {
            let cells = flow(&self.panels.iter().map(|p| p.size).collect::<Vec<_>>(), 12);
            for (p, c) in self.panels.iter_mut().zip(cells) {
                p.at = Some(layout::from_legacy(c.x, c.y, c.w, c.h));
            }
        }
        let mut placed: Vec<Rect> = self.panels.iter().filter_map(|p| p.at).collect();
        for p in self.panels.iter_mut().filter(|p| p.at.is_none()) {
            let s = layout::from_legacy(0, 0, p.size.w, p.size.h);
            let r = layout::first_fit(&placed, s.w, s.h);
            p.at = Some(r);
            placed.push(r);
        }
        for p in self.panels.iter_mut() {
            p.at = p.at.map(|r| r.fit(p.view.min_size()));
        }
        let mut rects = self.rects();
        layout::compact(&mut rects, None);
        self.set_rects(&rects);
    }

    /// パネルの置き場所（並びの順。settle の後なら全部ある）。
    pub fn rects(&self) -> Vec<Rect> {
        self.panels.iter().map(|p| p.at.unwrap_or(Rect { x: 0, y: 0, w: layout::COLS, h: 1 })).collect()
    }

    fn set_rects(&mut self, rects: &[Rect]) {
        for (p, r) in self.panels.iter_mut().zip(rects) {
            p.at = Some(*r);
        }
    }

    /// パネルを target へ動かした（大きさを変えた）ときの、全部の置き場所（落とす前に見せる形）。
    pub fn preview(&self, id: u64, target: Rect) -> Vec<Rect> {
        let Some(i) = self.panels.iter().position(|p| p.id == id) else { return self.rects() };
        layout::arrange(&self.rects(), i, target.fit(self.panels[i].view.min_size()))
    }

    /// パネルを target へ動かす（大きさを変える）。当たったパネルは下へ押され、全部が上へ寄る。
    pub fn place(&mut self, id: u64, target: Rect) {
        let rects = self.preview(id, target);
        self.set_rects(&rects);
    }

    /// パネルを写して、すぐ下に置く（下の物は押し下げる）。新しい番号を返す。
    pub fn duplicate(&mut self, id: u64) -> Option<u64> {
        let i = self.panels.iter().position(|p| p.id == id)?;
        let mut p = self.panels[i].clone();
        let new = self.next_panel_id();
        let at = p.at?;
        p.id = new;
        if !p.title.trim().is_empty() {
            p.title = format!("{}（写し）", p.title);
        }
        self.panels.insert(i + 1, p);
        self.place(new, Rect { y: at.bottom(), ..at });
        Some(new)
    }

    /// 列の値のスライサーを入れる・外す（同じ列の札は 1 つにまとめる）。
    pub fn toggle_value(&mut self, column: &str, value: &str) {
        use crate::query::Cond;
        if let Some(i) = self.slicers.iter().position(|f| f.column == column && matches!(f.cond, Cond::In { .. })) {
            if let Cond::In { values } = &mut self.slicers[i].cond {
                if let Some(k) = values.iter().position(|v| v == value) {
                    values.remove(k);
                } else {
                    values.push(value.to_string());
                }
                if values.is_empty() {
                    self.slicers.remove(i);
                }
            }
        } else {
            self.slicers.push(Filter::is_in(column, vec![value.to_string()]));
        }
    }

    /// 列の絞り込みを置き換える（範囲など。同じ列の札は 1 つ）。
    pub fn set_filter(&mut self, f: Filter) {
        self.slicers.retain(|s| s.column != f.column);
        self.slicers.push(f);
    }

    /// その列で、その値を選んでいるか（グラフの棒を強める）。
    pub fn is_picked(&self, column: &str, value: &str) -> bool {
        self.slicers
            .iter()
            .any(|f| f.column == column && matches!(&f.cond, crate::query::Cond::In { values } if values.iter().any(|v| v == value)))
    }

    /// 列でスライサーを使っているか。
    pub fn slices(&self, column: &str) -> bool {
        self.slicers.iter().any(|f| f.column == column)
    }
}

/// 升に並べた位置（12 列・段）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub x: u8,
    pub y: u16,
    pub w: u8,
    pub h: u8,
}

/// パネルを並べた順に、左上から詰めて置く（空いた所に収まる物は前へ詰める）。cols: 列の数（狭い窓では減らす）。
pub fn flow(sizes: &[Size], cols: u8) -> Vec<Cell> {
    let cols = cols.max(1);
    let mut used: Vec<Vec<bool>> = vec![];
    let free = |used: &Vec<Vec<bool>>, x: u8, y: u16, w: u8, h: u8| {
        (y..y + h as u16).all(|r| (x..x + w).all(|c| used.get(r as usize).is_none_or(|row| !row[c as usize])))
    };
    sizes
        .iter()
        .map(|s| {
            let w = s.w.clamp(1, cols);
            let h = s.h.max(1);
            let mut y = 0u16;
            loop {
                if let Some(x) = (0..=cols - w).find(|&x| free(&used, x, y, w, h)) {
                    for r in y..y + h as u16 {
                        while used.len() <= r as usize {
                            used.push(vec![false; cols as usize]);
                        }
                        for c in x..x + w {
                            used[r as usize][c as usize] = true;
                        }
                    }
                    return Cell { x, y, w, h };
                }
                y += 1;
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::parse;

    #[test]
    fn periods_count_back_from_the_latest_data() {
        let latest = parse("2026-10-02 14:05").unwrap();
        let p = Period::Last { days: 7 };
        assert_eq!(p.range(Some(latest)), Some((parse("2026-09-26").unwrap(), parse("2026-10-03").unwrap())));
        assert_eq!(Period::All.range(Some(latest)), None);
        assert_eq!(p.range(None), None, "日時の列が無ければ期間で絞らない");
        assert_eq!(Period::Last { days: 1 }.label(), "最新の日");
    }

    /// 最新の日がまだ途中（14:05 まで）なら、前の期間も同じ所（7 日前の 14:05）までと比べる。
    /// 丸 1 日ぶん多い前の期間と比べると、どの数も下がって見えてしまう。
    #[test]
    fn previous_period_stops_at_the_same_point_as_the_latest_data() {
        let latest = parse("2026-10-02 14:05").unwrap();
        let p = Period::Last { days: 7 };
        let (a, z) = p.previous(Some(latest)).unwrap();
        assert_eq!(a, parse("2026-09-19").unwrap());
        assert_eq!(z, parse("2026-09-25 14:05").unwrap() + 1, "前の期間の終わりは、最新の時刻の 7 日前（を含む）");
        // 決めた範囲がデータより先まであるときも同じ
        let r = Period::Range { from: parse("2026-09-30").unwrap(), to: parse("2026-10-05").unwrap() };
        assert_eq!(r.previous(Some(latest)), Some((parse("2026-09-25").unwrap(), parse("2026-09-27 14:05").unwrap() + 1)));
        // データが範囲の後ろまであれば、そのまま同じ長さ
        let r = Period::Range { from: parse("2026-09-01").unwrap(), to: parse("2026-09-08").unwrap() };
        assert_eq!(r.previous(Some(latest)), Some((parse("2026-08-25").unwrap(), parse("2026-09-01").unwrap())));
    }

    #[test]
    fn panels_pack_without_overlap() {
        let s = |w, h| Size { w, h };
        let cells = flow(&[s(3, 1), s(3, 1), s(3, 1), s(3, 1), s(8, 2), s(4, 2), s(12, 3)], 12);
        assert_eq!(cells[3], Cell { x: 9, y: 0, w: 3, h: 1 });
        assert_eq!(cells[4], Cell { x: 0, y: 1, w: 8, h: 2 });
        assert_eq!(cells[5], Cell { x: 8, y: 1, w: 4, h: 2 });
        assert_eq!(cells[6], Cell { x: 0, y: 3, w: 12, h: 3 });
        // 空いた所に後の小さな物が入る
        let cells = flow(&[s(8, 1), s(6, 1), s(4, 1)], 12);
        assert_eq!(cells[2], Cell { x: 8, y: 0, w: 4, h: 1 });
        // 狭い窓（6 列）では幅を詰める
        let cells = flow(&[s(12, 1), s(3, 1)], 6);
        assert_eq!(cells[0].w, 6);
    }

    fn sample_board() -> Board {
        let t = crate::sample::table(2000, parse("2026-10-02 12:00").unwrap());
        crate::suggest::auto_board(&SourceRef { path: "見本.sqlite3".into(), table: t.name.clone() }, &t, &crate::profile::profile(&t))
    }

    /// 古いボード（置き場所なし）は、前と同じ並びのまま今の升へ移る。
    #[test]
    fn old_boards_keep_their_arrangement() {
        let mut b = sample_board();
        let before = flow(&b.panels.iter().map(|p| p.size).collect::<Vec<_>>(), 12);
        b.settle();
        for (p, c) in b.panels.iter().zip(&before) {
            let r = p.at.unwrap();
            assert_eq!((r.x, r.w), (c.x * 2, c.w * 2), "{}", p.title());
        }
        // 置き場所はファイルに残り、読み直しても同じ
        let j = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Board>(&j).unwrap(), b);
        // 前の版のファイル（at が無い）も読める
        let old = j.replace(r#","at":"#, r#","old":"#);
        assert!(serde_json::from_str::<Board>(&old).unwrap().panels.iter().all(|p| p.at.is_none()));
    }

    /// 足したパネルは空いた所に入り、既にあるパネルは動かない。
    #[test]
    fn adding_a_panel_moves_nothing_else() {
        let mut b = sample_board();
        b.settle();
        let before = b.rects();
        let id = b.next_panel_id();
        b.panels.push(Panel::new(id, View::Kpi, Measure::count()));
        b.settle();
        assert_eq!(&b.rects()[..before.len()], &before[..]);
        let dup = b.duplicate(b.panels[0].id).unwrap();
        let (a, d) = (b.panel(b.panels[0].id).unwrap().at.unwrap(), b.panel(dup).unwrap().at.unwrap());
        assert_eq!((d.x, d.y, d.w), (a.x, a.bottom(), a.w), "写しはすぐ下");
    }

    /// 小さすぎる大きさにはしない（数字が読めなくなる）。
    #[test]
    fn panels_do_not_shrink_below_their_minimum() {
        let mut b = sample_board();
        b.settle();
        let id = b.panels[0].id;
        b.place(id, Rect { x: 0, y: 0, w: 1, h: 1 });
        let r = b.panel(id).unwrap().at.unwrap();
        assert_eq!((r.w, r.h), View::Kpi.min_size());
    }

    #[test]
    fn toggling_a_value_builds_one_chip_per_column() {
        let mut b = Board {
            id: "b".into(),
            name: "x".into(),
            links: vec![],
            source: SourceRef { path: "a.parquet".into(), table: "a".into() },
            time_column: None,
            period: Period::All,
            slicers: vec![],
            panels: vec![],
        };
        b.toggle_value("設備", "CR1");
        b.toggle_value("設備", "SL2");
        assert_eq!(b.slicers.len(), 1);
        assert!(b.is_picked("設備", "SL2"));
        b.toggle_value("設備", "CR1");
        b.toggle_value("設備", "SL2");
        assert!(b.slicers.is_empty(), "最後の値を外すと札も消える");
        b.panels.push(Panel::new(1, View::Kpi, Measure::count()));
        b.settle();
        let j = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Board>(&j).unwrap(), b);
    }

    /// つないだ表はボードと一緒に残り、前の版のファイル（links が無い）も読める。
    #[test]
    fn links_are_saved_with_the_board() {
        use crate::combine::Link;
        let mut b = sample_board();
        let src = SourceRef { path: "a.sqlite3".into(), table: "マスタ".into() };
        b.links = vec![Link::Join { source: src.clone(), left: "設備".into(), right: "設備".into() }, Link::Append { source: src }];
        let j = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Board>(&j).unwrap(), b);
        b.links.clear();
        let j = serde_json::to_string(&b).unwrap();
        assert!(!j.contains("links"), "つないでいなければ書かない（前の版と同じファイル）");
        assert_eq!(serde_json::from_str::<Board>(&j).unwrap(), b);
    }
}
