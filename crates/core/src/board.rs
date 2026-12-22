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
            Period::Range { from, to } => crate::time::date_span(*from, *to - 1),
        }
    }

    /// 暦の区切りの期間（今週・先週・今月・先月）。データの最新の日を「今」として数える（古いファイルでも中身のある所を指す）。
    /// 週は月曜から。v0.11.0（Web のダッシュボードと同じく、決まった長さのほかに暦で選べるように）。
    pub fn calendar(latest: Option<i64>) -> Vec<(&'static str, Period)> {
        let Some(l) = latest else { return vec![] };
        let range = |from: i64, to: i64| Period::Range { from, to };
        let (week, month) = (Bucket::Week.floor(l), Bucket::Month.floor(l));
        let last_month = Bucket::Month.floor(month - 1);
        vec![
            ("今週", range(week, week + 7 * DAY)),
            ("先週", range(week - 7 * DAY, week)),
            ("今月", range(month, Bucket::Month.next(month))),
            ("先月", range(last_month, month)),
        ]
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
    /// 2 つの項目の組ごとの数（濃いほど多い表）
    Cross,
    /// 2 つの数の列の関係（行ごとの点と、引いた直線）
    Scatter,
    /// 1 つの数の列の値の散らばり（区切りごとの行の数。ヒストグラム）
    Hist,
    /// 項目の値を並べて、押して絞る札（ボード全体に効く）
    Slicer,
    /// 1 行を開始〜終了の棒にして、行の列ごとに時の上へ並べる（ガントチャート）
    Gantt,
    /// 棒（色分けなら積み上げ）に、ほかの数え方の線を重ねる（複合グラフ。単位の違う線は右の目盛り）
    Combo,
}

impl View {
    pub const ALL: [View; 11] = [
        View::Kpi,
        View::Bar,
        View::Column,
        View::Line,
        View::Combo,
        View::Cross,
        View::Hist,
        View::Scatter,
        View::Gantt,
        View::Slicer,
        View::Table,
    ];

    pub fn label(self) -> &'static str {
        match self {
            View::Kpi => "数字",
            View::Bar => "項目の比べ",
            View::Column => "推移（棒）",
            View::Line => "推移（線）",
            View::Table => "明細",
            View::Cross => "クロス集計",
            View::Scatter => "散布図",
            View::Hist => "分布",
            View::Slicer => "スライサー",
            View::Gantt => "ガントチャート",
            View::Combo => "複合グラフ",
        }
    }

    /// 1 画面に収めるために低くするときの下限（幅・段）。大きさを変えるときの最小より高めにする
    /// （最小まで潰すと、複合グラフは凡例と目盛りだけ・明細は 1 行だけになり、収めても読めない）。
    pub fn squeeze_floor(self) -> (u8, u16) {
        let (w, h) = self.min_size();
        let floor = match self {
            View::Gantt => 12,
            View::Combo | View::Scatter => 9,
            View::Table => 8,
            View::Column | View::Line | View::Hist => 7,
            View::Cross => 6,
            _ => h,
        };
        (w, h.max(floor))
    }

    /// 低くしても中身が欠けないか（描き縮めるだけの見せ方）。横棒・明細・スライサー・クロス集計・ガントは行が隠れる。
    pub fn elastic(self) -> bool {
        matches!(self, View::Column | View::Line | View::Combo | View::Scatter | View::Hist)
    }

    /// 狭い札に書く短い名前（組む欄の見せ方の札は 4 つ並びで、長い名前は枠からはみ出す）。
    pub fn short(self) -> &'static str {
        match self {
            View::Gantt => "ガント",
            v => v.label(),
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
            View::Cross => "設備 × 合金 のように 2 つの項目の組を表で。濃いほど多い",
            View::Scatter => "板厚と重量のように、2 つの数の関係を点で",
            View::Hist => "板厚のように、1 つの数の値がどこに多いか・どれだけばらつくかを棒で",
            View::Slicer => "値を並べて、押してボード全体を絞る",
            View::Gantt => "1 行を開始〜終了の棒にして、設備などの行ごとに時の上へ並べる",
            View::Combo => "積み上げの棒に、率や累計の線を重ねる。単位の違う線は右の目盛り",
        }
    }

    /// 日時の列が要るか。
    pub fn needs_time(self) -> bool {
        matches!(self, View::Column | View::Line)
    }

    /// 色分け（もう 1 つの項目）を使えるか。
    pub fn can_split(self) -> bool {
        matches!(self, View::Bar | View::Column | View::Line | View::Cross | View::Scatter | View::Gantt | View::Combo)
    }

    /// これより小さくすると中身が読めない大きさ（24 列の升の列・段）。
    pub fn min_size(self) -> (u8, u16) {
        match self {
            View::Kpi => (4, 4),
            View::Bar => (5, 5),
            View::Column | View::Line => (6, 5),
            View::Combo => (8, 6),
            View::Table | View::Cross => (8, 6),
            View::Scatter => (6, 6),
            View::Hist => (6, 5),
            View::Slicer => (4, 4),
            View::Gantt => (10, 7),
        }
    }

    /// 新しく作るときの大きさ（幅は 12 列のうち・高さは段）。
    pub fn default_size(self) -> Size {
        match self {
            View::Kpi => Size { w: 3, h: 1 },
            View::Bar => Size { w: 4, h: 2 },
            View::Column | View::Line => Size { w: 8, h: 2 },
            View::Combo => Size { w: 8, h: 3 },
            View::Table => Size { w: 12, h: 3 },
            View::Cross => Size { w: 8, h: 3 },
            View::Scatter => Size { w: 6, h: 3 },
            View::Hist => Size { w: 6, h: 2 },
            View::Slicer => Size { w: 3, h: 2 },
            View::Gantt => Size { w: 12, h: 3 },
        }
    }
}

/// パネルの最初の大きさ（12 列の升の幅・146px の段の高さ。置き場所を決める元）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Size {
    pub w: u8,
    pub h: u8,
}

/// 複合グラフに重ねる線 1 本。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub measure: Measure,
    /// どちらの目盛りで読むか（自動: 棒と同じ単位で桁も近ければ左、違えば右）
    #[serde(default, skip_serializing_if = "is_default")]
    pub side: Side,
    /// 値をそのまま・累計・累積比率で描く
    #[serde(default, skip_serializing_if = "is_default")]
    pub accum: Accum,
}

impl Layer {
    pub fn new(measure: Measure) -> Self {
        Layer { measure, side: Side::Auto, accum: Accum::None }
    }

    /// 線の名前（凡例・見出し）。
    pub fn label(&self) -> String {
        self.label_with(&|_| false)
    }

    /// 線の名前。yes_no: その列がはい/いいえか（`Measure::label_with`）。
    pub fn label_with(&self, yes_no: &dyn Fn(&str) -> bool) -> String {
        let m = self.measure.label_with(yes_no);
        match self.accum {
            Accum::None => m,
            Accum::Running => format!("{m}の累計"),
            Accum::Share => format!("{m}の累積比率"),
        }
    }
}

/// 線を読む目盛り。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Auto,
    Left,
    Right,
}

/// 線の値の積み方。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Accum {
    /// 区切り・項目ごとの値のまま
    #[default]
    None,
    /// 左から足し上げた値（推移なら「ここまでの合計」）
    Running,
    /// 足し上げた値の、全体に対する割合（パレート図の線。右の目盛りの 0〜100%）
    Share,
}

impl Accum {
    pub const ALL: [Accum; 3] = [Accum::None, Accum::Running, Accum::Share];

    pub fn label(self) -> &'static str {
        match self {
            Accum::None => "そのまま",
            Accum::Running => "累計",
            Accum::Share => "累積比率",
        }
    }
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// 複合グラフに重ねられる線の数（色で見分けられ、目盛りを読み違えない数）。
pub const LAYERS_MAX: usize = 3;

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
    /// 散布図の横の列（縦は measure の列）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<String>,
    /// 色分けの列（棒・推移を積み上げ・線で分ける。クロス集計では列の見出し）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<String>,
    /// ガントチャートの開始・終了の日時の列（終了が空の行は、まだ続いている物として表の最新の時刻まで描く）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    /// ガントチャートの棒に書く字の列（ロット番号など）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// 時の区切り（推移の区切り・ガントチャートの目盛り。None は期間の長さから自動）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<Bucket>,
    /// 横棒の本数
    #[serde(default = "default_top")]
    pub top: usize,
    /// 明細に出す列（空なら左から 8 列）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    /// 複合グラフで棒に重ねる線（棒は measure と split。横は group、無ければ日時の列）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    /// このパネルだけの絞り込み
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    pub size: Size,
    /// 升の上の置き場所（無ければ settle で決める）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Rect>,
    /// 置いてあるページ（0 から）
    #[serde(default, skip_serializing_if = "is_zero")]
    pub page: u16,
}

fn default_top() -> usize {
    10
}

fn is_zero(n: &u16) -> bool {
    *n == 0
}

impl Panel {
    pub fn new(id: u64, view: View, measure: Measure) -> Self {
        Panel {
            id,
            title: String::new(),
            view,
            measure,
            group: None,
            x: None,
            split: None,
            start: None,
            end: None,
            label: None,
            bucket: None,
            top: default_top(),
            columns: vec![],
            layers: vec![],
            filters: vec![],
            size: view.default_size(),
            at: None,
            page: 0,
        }
    }

    /// 複合グラフの棒と 1 本めの線を入れ替える（棒で数えていた物を線に、線で数えていた物を棒に）。
    /// 線を積んでいる（累計・累積比率）ときは、棒にすると意味が変わるので入れ替えない（偽を返す）。
    /// 積み上げ（色分け）は棒に残る。線の目盛りは自動に戻す（単位が変わるので、左右は改めて決める）。
    pub fn swap_combo(&mut self) -> bool {
        let Some(l) = self.layers.first_mut().filter(|l| l.accum == Accum::None) else { return false };
        if self.view != View::Combo {
            return false;
        }
        std::mem::swap(&mut self.measure, &mut l.measure);
        l.side = Side::Auto;
        true
    }

    /// 見出し（決めていなければ、何を数えたかの言葉）。
    pub fn title(&self) -> String {
        self.title_with(&|_| false)
    }

    /// 見出し。yes_no: その列がはい/いいえか（はい/いいえの平均を「◯◯の割合」と呼ぶ。表を知る画面から呼ぶ）。
    pub fn title_with(&self, yes_no: &dyn Fn(&str) -> bool) -> String {
        if !self.title.trim().is_empty() {
            return self.title.clone();
        }
        let m = self.measure.label_with(yes_no);
        let by = self.split.as_deref().map(|s| format!("（{s}別）")).unwrap_or_default();
        match self.view {
            View::Kpi => m,
            View::Bar => match &self.group {
                Some(g) => format!("{g}ごとの{m}{by}"),
                None => m,
            },
            View::Column | View::Line => format!("{m}の推移{by}"),
            View::Table => "明細".into(),
            View::Cross => match (&self.group, &self.split) {
                (Some(g), Some(s)) => format!("{g} × {s} の{m}"),
                _ => format!("{m}のクロス集計"),
            },
            View::Scatter => match (&self.x, &self.measure.column) {
                (Some(x), Some(y)) => format!("{x} と {y}{by}"),
                _ => "散布図".into(),
            },
            View::Hist => self.x.as_deref().map_or("分布".into(), |x| format!("{x}の分布")),
            View::Slicer => self.group.as_deref().map_or("スライサー".into(), |g| format!("{g}で絞る")),
            View::Gantt => match &self.group {
                Some(g) => format!("{g}ごとのガントチャート{by}"),
                None => "ガントチャート".into(),
            },
            View::Combo => {
                let lines: Vec<String> = self.layers.iter().map(|l| l.label_with(yes_no)).collect();
                let and = if lines.is_empty() { String::new() } else { format!("と{}", lines.join("・")) };
                match &self.group {
                    Some(g) => format!("{g}ごとの{m}{and}{by}"),
                    None => format!("{m}{and}の推移{by}"),
                }
            }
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
    /// ページの名前（空の名前は「ページ 1」のように番号で呼ぶ。空の並びは 1 ページだけ）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<String>,
    /// 今見ているページ（0 から）
    #[serde(default, skip_serializing_if = "is_zero")]
    pub page: u16,
    /// 下へ積む（升の段の高さを決めて、はみ出した分は下へ送って見る）。偽なら 1 画面に収める（段の高さを画面に合わせる）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scroll: bool,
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

    /// ページの数（1 以上）。
    pub fn page_count(&self) -> u16 {
        self.pages.len().max(1) as u16
    }

    /// ページの名前（決めていなければ「ページ 2」）。
    pub fn page_name(&self, page: u16) -> String {
        match self.pages.get(page as usize).map(|n| n.trim()) {
            Some(n) if !n.is_empty() => n.to_string(),
            _ => format!("ページ {}", page + 1),
        }
    }

    /// そのページのパネル（並びの順）。
    pub fn on_page(&self, page: u16) -> impl Iterator<Item = &Panel> {
        self.panels.iter().filter(move |p| p.page == page)
    }

    /// ページを足して、そこへ移る。足したページの番号を返す。
    pub fn add_page(&mut self) -> u16 {
        if self.pages.is_empty() {
            self.pages.push(String::new());
        }
        self.pages.push(String::new());
        self.page = self.page_count() - 1;
        self.page
    }

    /// ページの名前を変える（空なら番号で呼ぶ）。
    pub fn rename_page(&mut self, page: u16, name: &str) {
        if page >= self.page_count() {
            return;
        }
        if self.pages.is_empty() {
            self.pages.push(String::new());
        }
        // 番号の名前（「ページ 2」）のままなら、名前は決めない（前のページを外したら番号が詰まる）
        let name = name.trim();
        let auto = format!("ページ {}", page + 1);
        self.pages[page as usize] = if name == auto { String::new() } else { name.to_string() };
        self.tidy_pages();
    }

    /// ページを隣と入れ替える（by: -1 で左へ、1 で右へ）。見ているページも付いていく。
    pub fn shift_page(&mut self, page: u16, by: i32) {
        let to = page as i32 + by;
        if page >= self.page_count() || to < 0 || to >= self.page_count() as i32 {
            return;
        }
        let to = to as u16;
        self.pages.swap(page as usize, to as usize);
        for p in self.panels.iter_mut() {
            if p.page == page {
                p.page = to;
            } else if p.page == to {
                p.page = page;
            }
        }
        if self.page == page {
            self.page = to;
        } else if self.page == to {
            self.page = page;
        }
    }

    /// ページを、そこのパネルごと外す（最後の 1 ページは外さない）。外したら true。
    pub fn remove_page(&mut self, page: u16) -> bool {
        if self.page_count() <= 1 || page >= self.page_count() {
            return false;
        }
        self.panels.retain(|p| p.page != page);
        for p in self.panels.iter_mut().filter(|p| p.page > page) {
            p.page -= 1;
        }
        self.pages.remove(page as usize);
        if self.page > page || self.page >= self.page_count() {
            self.page = self.page.saturating_sub(1);
        }
        self.tidy_pages();
        true
    }

    /// パネルをほかのページへ移す（移した先の空いた所に入る。元のページに残る空きは、となりを伸ばして埋める）。
    pub fn move_to_page(&mut self, id: u64, page: u16) {
        if page >= self.page_count() {
            return;
        }
        if let Some(p) = self.panel_mut(id)
            && p.page != page
        {
            let from = p.page;
            p.page = page;
            p.at = None;
            self.settle();
            self.close_gaps(from);
        }
    }

    /// パネルを外す（残る空きは、下の物を上げ、それでも残れば、となりを伸ばして埋める）。外したら true。
    pub fn remove_panel(&mut self, id: u64) -> bool {
        let Some(page) = self.panel(id).map(|p| p.page) else { return false };
        self.panels.retain(|p| p.id != id);
        self.settle();
        self.close_gaps(page.min(self.page_count() - 1));
        true
    }

    /// パネルを、その段の空いている幅いっぱいまで左右へ広げる（足したパネルが段の 1/3 に置かれ、横に大きな空きが残るのを防ぐ）。
    pub fn widen_into_row(&mut self, id: u64) {
        let Some(i) = self.panels.iter().position(|p| p.id == id) else { return };
        let page = self.panels[i].page;
        let others: Vec<Rect> = self.indices(page).into_iter().filter(|&j| j != i).map(|j| self.rect(j)).collect();
        let mut r = self.rect(i);
        let free = |c: &Rect| !others.iter().any(|o| o.overlaps(c));
        while r.x + r.w < layout::COLS && free(&Rect { x: r.x + r.w, w: 1, ..r }) {
            r.w += 1;
        }
        while r.x > 0 && free(&Rect { x: r.x - 1, w: 1, ..r }) {
            r.x -= 1;
            r.w += 1;
        }
        self.panels[i].at = Some(r);
    }

    /// そのページの段の数を cap 以下にする（1 画面に収める型で、段が細かくなりすぎるとき。layout::squeeze）。変えたら true。
    /// floor: パネルごとの下限（幅・段）。横棒なら棒が全部見える高さなど、表の中身を知っている側が決める。
    pub fn squeeze_page(&mut self, page: u16, cap: u16, floor: impl Fn(&Panel) -> u16) -> bool {
        let before = self.rects();
        let after = self.squeezed(before.clone(), page, cap, floor);
        for (p, r) in self.panels.iter_mut().zip(&after) {
            p.at = Some(*r);
        }
        after != before
    }

    /// 全部の置き場所 all のうち、page のパネルを cap 段に収めた形（ボードは変えない）。引いている間の影にも使う
    /// （落とした後に収めて形が変わるなら、落とす前の影にもその形を見せる）。
    pub fn squeezed(&self, mut all: Vec<Rect>, page: u16, cap: u16, floor: impl Fn(&Panel) -> u16) -> Vec<Rect> {
        let idx = self.indices(page);
        let mut rects: Vec<Rect> = idx.iter().map(|&i| all[i]).collect();
        let mins: Vec<(u8, u16)> = idx
            .iter()
            .zip(&rects)
            .map(|(&i, r)| {
                let p = &self.panels[i];
                let (w, h) = p.view.squeeze_floor();
                // 下限は今の高さより高くしない（低くしないだけ）
                (w, h.max(floor(p)).min(r.h))
            })
            .collect();
        let elastic: Vec<bool> = idx.iter().map(|&i| self.panels[i].view.elastic()).collect();
        layout::squeeze(&mut rects, &mins, &elastic, cap);
        for (&i, r) in idx.iter().zip(rects) {
            all[i] = r;
        }
        all
    }

    /// そのページの空き（下に物があるのに何も無い所）を、となりのパネルを伸ばして埋める。
    /// 人が置いた大きさを変えるので、物が無くなったとき（外す・ほかのページへ移す）だけに使う。
    pub fn close_gaps(&mut self, page: u16) {
        self.settle_page(page, true);
    }

    /// 1 ページだけで名前も無ければ、ファイルに書かない（前の版と同じファイル）。
    fn tidy_pages(&mut self) {
        if self.pages.len() == 1 && self.pages[0].is_empty() {
            self.pages.clear();
        }
    }

    /// そのページのパネルの置き場所。
    pub fn page_rects(&self, page: u16) -> Vec<Rect> {
        self.indices(page).into_iter().map(|i| self.rect(i)).collect()
    }

    /// そのページのパネルの番号（並びの順）。
    fn indices(&self, page: u16) -> Vec<usize> {
        (0..self.panels.len()).filter(|&i| self.panels[i].page == page).collect()
    }

    /// 置き場所の無いパネルに置き場所を決め、ページごとに上へ寄せる（ボードを変えたら毎回）。
    /// ページのどれも置き場所を持たない（古いボード・作ったばかり）なら、並びの順に詰めた形をそのまま移す。
    pub fn settle(&mut self) {
        let last = self.page_count() - 1;
        self.page = self.page.min(last);
        for p in self.panels.iter_mut() {
            p.page = p.page.min(last);
        }
        for page in 0..=last {
            self.settle_page(page, false);
        }
    }

    fn settle_page(&mut self, page: u16, stretch: bool) {
        let idx = self.indices(page);
        if idx.iter().all(|&i| self.panels[i].at.is_none()) {
            let cells = flow(&idx.iter().map(|&i| self.panels[i].size).collect::<Vec<_>>(), 12);
            for (&i, c) in idx.iter().zip(cells) {
                self.panels[i].at = Some(layout::from_legacy(c.x, c.y, c.w, c.h));
            }
        }
        let mut placed: Vec<Rect> = idx.iter().filter_map(|&i| self.panels[i].at).collect();
        for &i in &idx {
            let p = &mut self.panels[i];
            if p.at.is_none() {
                let s = layout::from_legacy(0, 0, p.size.w, p.size.h);
                let r = layout::first_fit(&placed, s.w, s.h);
                p.at = Some(r);
                placed.push(r);
            }
            p.at = p.at.map(|r| r.fit(p.view.min_size()));
        }
        let mut rects: Vec<Rect> = idx.iter().map(|&i| self.rect(i)).collect();
        layout::compact(&mut rects, None);
        // ふだんの整えは上へ寄せるだけ。空きへ移す・伸ばすのは、物が無くなったとき（close_gaps）だけ。
        // 毎回移すと、人がわざと下へ落としたパネルまで、自分の抜けた穴へ戻ってしまう（v0.10.0 の 2 回目の評価 B1）
        if stretch {
            layout::fill_holes(&mut rects, None);
        }
        for (&i, r) in idx.iter().zip(rects) {
            self.panels[i].at = Some(r);
        }
    }

    fn rect(&self, i: usize) -> Rect {
        self.panels[i].at.unwrap_or(Rect { x: 0, y: 0, w: layout::COLS, h: 1 })
    }

    /// パネルの置き場所（並びの順。ページはパネルごとに違う。settle の後なら全部ある）。
    pub fn rects(&self) -> Vec<Rect> {
        (0..self.panels.len()).map(|i| self.rect(i)).collect()
    }

    /// パネルを target へ動かした（大きさを変えた）ときの、全部の置き場所（落とす前に見せる形）。
    /// 動くのは同じページのパネルだけ。
    pub fn preview(&self, id: u64, target: Rect) -> Vec<Rect> {
        self.preview_with(id, target, true)
    }

    fn preview_with(&self, id: u64, target: Rect, bands: bool) -> Vec<Rect> {
        let mut all = self.rects();
        let Some(i) = self.panels.iter().position(|p| p.id == id) else { return all };
        let idx = self.indices(self.panels[i].page);
        let me = idx.iter().position(|&j| j == i).unwrap_or(0);
        let sub: Vec<Rect> = idx.iter().map(|&j| all[j]).collect();
        let mins: Vec<(u8, u16)> = idx.iter().map(|&j| self.panels[j].view.min_size()).collect();
        let moved = layout::arrange_with(&sub, &mins, me, target.fit(self.panels[i].view.min_size()), bands);
        for (&j, r) in idx.iter().zip(moved) {
            all[j] = r;
        }
        all
    }

    /// パネルを target へ動かす（大きさを変える）。当たったパネルは下へ押され、全部が上へ寄る。
    pub fn place(&mut self, id: u64, target: Rect) {
        let rects = self.preview(id, target);
        for (p, r) in self.panels.iter_mut().zip(rects) {
            p.at = Some(r);
        }
    }

    /// 新しいパネルを今のページの target に置いたときの、全部の置き場所と、新しいパネルの置き場所（落とす前に見せる形）。
    pub fn preview_new(&self, view: View, target: Rect) -> (Vec<Rect>, Rect) {
        let mut all = self.rects();
        let idx = self.indices(self.page);
        let mut sub: Vec<Rect> = idx.iter().map(|&j| all[j]).collect();
        sub.push(target);
        let mut mins: Vec<(u8, u16)> = idx.iter().map(|&j| self.panels[j].view.min_size()).collect();
        mins.push(view.min_size());
        let moved = layout::arrange(&sub, &mins, idx.len(), target.fit(view.min_size()));
        for (&j, r) in idx.iter().zip(&moved) {
            all[j] = *r;
        }
        (all, moved[idx.len()])
    }

    /// 新しいパネルを今のページの target に置く（当たったパネルは下へ押される）。
    pub fn insert(&mut self, mut p: Panel, target: Rect) {
        let (rects, at) = self.preview_new(p.view, target);
        for (q, r) in self.panels.iter_mut().zip(rects) {
            q.at = Some(r);
        }
        p.page = self.page;
        p.at = Some(at);
        self.panels.push(p);
    }

    /// パネルを写して、すぐ下に置く（下の物は押し下げる）。新しい番号を返す。
    pub fn duplicate(&mut self, id: u64) -> Option<u64> {
        let i = self.panels.iter().position(|p| p.id == id)?;
        let mut p = self.panels[i].clone();
        let new = self.next_panel_id();
        let at = p.at?;
        p.id = new;
        if !p.title.trim().is_empty() {
            p.title = format!("{}（複製）", p.title);
        }
        self.panels.insert(i + 1, p);
        let rects = self.preview_with(new, Rect { y: at.bottom(), ..at }, false);
        for (p, r) in self.panels.iter_mut().zip(rects) {
            p.at = Some(r);
        }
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

    /// その列の絞り込みをすべて外す（スライサーの「すべて」）。
    pub fn clear_column(&mut self, column: &str) {
        self.slicers.retain(|f| f.column != column);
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
        // 暦の区切り（最新が 10/2 金 14:05 → 今週は 9/28 月から、今月は 10/1 から、先月は 9 月）
        let cal = Period::calendar(Some(latest));
        assert_eq!(cal[0].1, Period::Range { from: parse("2026-09-28").unwrap(), to: parse("2026-10-05").unwrap() });
        assert_eq!(cal[1].1, Period::Range { from: parse("2026-09-21").unwrap(), to: parse("2026-09-28").unwrap() });
        assert_eq!(cal[2].1, Period::Range { from: parse("2026-10-01").unwrap(), to: parse("2026-11-01").unwrap() });
        assert_eq!(cal[3].1, Period::Range { from: parse("2026-09-01").unwrap(), to: parse("2026-10-01").unwrap() });
        assert_eq!(cal[3].1.label(), "2026/09/01〜09/30");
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

    /// 下へ落としたパネルは、落とした所に留まる（整えで元の穴へ戻らない。影＝結果）。
    #[test]
    fn a_panel_dropped_lower_stays_where_the_shadow_was() {
        let mut b = sample_board();
        b.settle();
        for k in 0..b.panels.len() {
            let mut c = b.clone();
            let id = c.panels[k].id;
            let r = c.panels[k].at.unwrap();
            let target = Rect { x: (layout::COLS - r.w).min(8), y: layout::depth(&c.rects()).saturating_sub(4), ..r };
            let shadow = c.preview(id, target);
            c.place(id, target);
            c.settle();
            assert_eq!(c.rects(), shadow, "{k}");
        }
    }

    /// 外したり、ほかのページへ移したりしても、残ったパネルの間に空きを残さない（v0.10.0）。
    #[test]
    fn removing_or_moving_away_leaves_no_holes() {
        for k in 0..sample_board().panels.len() {
            let mut b = sample_board();
            b.settle();
            let id = b.panels[k].id;
            assert!(b.remove_panel(id));
            b.settle();
            assert_eq!(layout::holes(&b.rects()), 0, "{k} を外した: {:?}", b.rects());
            let mut b = sample_board();
            b.settle();
            b.add_page();
            let id = b.panels[k].id;
            b.move_to_page(id, 1);
            b.settle();
            let left: Vec<Rect> = b.panels.iter().filter(|p| p.page == 0).filter_map(|p| p.at).collect();
            assert_eq!(layout::holes(&left), 0, "{k} を移した: {left:?}");
        }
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

    /// 列を升へ落として作ったパネルは、落とした所に入り、当たったパネルは下へ押される（見せた形と同じ）。
    #[test]
    fn a_dropped_panel_lands_where_it_was_shown() {
        let mut b = sample_board();
        b.settle();
        let first = b.panels[0].at.unwrap();
        let target = Rect { x: first.x, y: first.y, w: 8, h: 8 };
        let (shown, at) = b.preview_new(View::Bar, target);
        let id = b.next_panel_id();
        b.insert(Panel::new(id, View::Bar, Measure::count()), target);
        assert_eq!(b.panel(id).unwrap().at, Some(at));
        assert_eq!(&b.rects()[..shown.len()], &shown[..]);
        assert_eq!((at.x, at.y), (target.x, target.y));
        assert!(b.panels[0].at.unwrap().y >= at.bottom(), "下へ押された");
        let mut all = b.rects();
        all.sort_by_key(|r| (r.y, r.x));
        assert!(all.iter().enumerate().all(|(i, r)| all[i + 1..].iter().all(|o| !o.overlaps(r))));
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
            pages: vec![],
            page: 0,
            scroll: false,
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
        b.links = vec![
            Link::join(src.clone(), vec![("設備".into(), "設備".into()), ("工程".into(), "工程".into())]),
            Link::Append { source: src },
        ];
        let j = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Board>(&j).unwrap(), b);
        b.links.clear();
        let j = serde_json::to_string(&b).unwrap();
        assert!(!j.contains("links"), "つないでいなければ書かない（前の版と同じファイル）");
        assert_eq!(serde_json::from_str::<Board>(&j).unwrap(), b);
    }

    /// ページごとに置き場所を持ち、ほかのページのパネルは動かない。
    #[test]
    fn pages_keep_their_own_layout() {
        let mut b = sample_board();
        b.settle();
        let first = b.rects();
        let n = b.panels.len();
        assert_eq!((b.page_count(), b.page_name(0)), (1, "ページ 1".to_string()));
        // ページを足すと、そこへ移る。足したパネルはそのページの左上
        assert_eq!(b.add_page(), 1);
        let id = b.next_panel_id();
        let mut p = Panel::new(id, View::Kpi, Measure::count());
        p.page = b.page;
        b.panels.push(p);
        b.settle();
        let r = b.panel(id).unwrap().at.unwrap();
        assert_eq!((r.x, r.y), (0, 0), "空のページの左上");
        assert_eq!(&b.rects()[..n], &first[..], "前のページは動かない");
        // 2 ページ目で動かしても、1 ページ目は動かない
        b.place(id, Rect { x: 0, y: 0, w: 24, h: 4 });
        assert_eq!(&b.rects()[..n], &first[..]);
        assert_eq!(b.on_page(1).count(), 1);
        // パネルを 2 ページ目へ移すと、空いた所に入る
        let moved = b.panels[0].id;
        b.move_to_page(moved, 1);
        b.settle();
        let a = b.panel(moved).unwrap().at.unwrap();
        assert!(a.y >= 4, "先にあるパネルと重ならない: {a:?}");
        assert_eq!(b.on_page(0).count(), n - 1);
        // 名前は残り、読み直しても同じ
        b.rename_page(1, "  品質  ");
        assert_eq!(b.page_name(1), "品質");
        // 並べ替えると、パネルも見ているページも付いていく
        b.shift_page(1, -1);
        assert_eq!((b.page_name(0), b.page, b.on_page(0).count()), ("品質".to_string(), 0, 2));
        b.shift_page(0, 1);
        assert_eq!((b.page_name(1), b.page, b.on_page(1).count()), ("品質".to_string(), 1, 2));
        b.shift_page(1, 1);
        assert_eq!(b.page, 1, "端より先へは動かない");
        b.rename_page(0, "ページ 1");
        assert!(b.pages[0].is_empty(), "番号の名前は決めない");
        let j = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Board>(&j).unwrap(), b);
        // ページを外すと、そこのパネルも外れ、後ろのページは前へ詰まる
        b.add_page();
        b.panels.push(Panel { page: 2, ..Panel::new(b.next_panel_id(), View::Kpi, Measure::count()) });
        assert!(b.remove_page(1));
        b.settle();
        assert_eq!(b.page_count(), 2);
        assert_eq!(b.on_page(1).count(), 1, "3 ページ目にあった物が 2 ページ目に");
        assert_eq!(b.page, 1);
        assert!(b.remove_page(1));
        assert!(!b.remove_page(0), "最後の 1 ページは外さない");
        let j = serde_json::to_string(&b).unwrap();
        assert!(!j.contains("pages") && !j.contains(r#""page""#), "1 ページなら前の版と同じファイル: {j}");
    }
}
