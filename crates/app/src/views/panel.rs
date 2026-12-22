//! パネル 1 枚（見出し・中身）。中身は数えた答え（gb_core::eval::Out）を描くだけ。
//!
//! 決め:
//! - 見出しは「何を数えたか」の言葉（自分で付けた名前があればそれ）。控えに期間と絞り込みの数。
//! - 押せる物（横棒の行）は指を乗せると地が変わる（押せると分かる）。押すとボード全体がその値で絞られる。
//! - 操作（組む・写す・外す）はいつも見せる（隠すと、あることに気づけない）。目を引かないよう淡い色で、指を乗せると濃く。
//! - 見出しの左の ⠿ と見出しを引くと動かせる（指の形が変わる）。右下の角を引くと大きさが変わる。

use super::charts::{self, Line, Points, value_text};
use super::cross;
use crate::state::{Pan, state};
use crate::theme::{Lift, Nums, RADIUS_LG, alpha, c, fs, lift, pal, u};
use crate::widgets::{Ico, btn_icon, icon, tip};
use gb_core::board::{Board, Panel, Period, View};
use gb_core::eval::{Kpi, Out};
use gb_core::profile::ColumnStat;
use gb_core::query::Series;
use gb_core::table::Kind;
use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, Pixels, Point, SharedString, div, point, relative};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

/// 「前の 30 日より」など（前の期間と比べた言葉）。
fn compare_words(p: &Period) -> Option<String> {
    match p {
        Period::All => None,
        Period::Last { days: 1 } => Some("前の日より".into()),
        Period::Last { days } => Some(format!("前の {days} 日より")),
        Period::Range { .. } => Some("前の同じ長さより".into()),
    }
}

pub(super) fn unit(p: &Panel) -> &'static str {
    if p.measure.agg == gb_core::query::Agg::Count { " 件" } else { "" }
}

/// パネルの控えの言葉（何で数えたか）。見えている物と合う言葉にする（数えた答えがあれば、それに合わせる）。
fn subtitle(p: &Panel, out: Option<&Out>, yes_no: &dyn Fn(&str) -> bool) -> String {
    // 見えている項目の数（「ほか」にまとめた物は数えない）・残した数・区切り・途中の時刻
    let (shown, rest, bucket, through) = match out {
        Some(Out::Series { series: s, .. }) => (s.keys.len(), s.rest.map_or(0, |r| r.0), s.bucket, s.through),
        Some(Out::Cross { cross: x, .. }) => {
            (x.rows.iter().filter(|k| !matches!(k, gb_core::query::Key::Rest(_))).count(), x.rest_rows, x.bucket, x.through)
        }
        Some(Out::Combo(x)) => (x.keys.iter().filter(|k| !matches!(k, gb_core::query::Key::Rest(_))).count(), x.rest, x.bucket, x.through),
        _ => (0, 0, None, None),
    };
    let counted = matches!(out, Some(Out::Series { .. } | Out::Cross { .. } | Out::Combo(_)));
    // 項目で並べるか（複合グラフは横が項目のとき）
    let by_item = matches!(p.view, View::Bar | View::Cross) || (p.view == View::Combo && bucket.is_none() && p.group.is_some());
    let mut parts = vec![];
    match p.view {
        // 数字のパネルは期間を言わない（上の帯の期間と同じ事をくり返すだけ。比べの言葉が「前の 30 日」と言う）
        View::Kpi => {}
        _ if by_item => parts.push(match (counted, rest) {
            (false, _) => format!("多い順 {} 件", p.top),
            (true, 0) => format!("多い順 · 全 {shown} 種類"),
            (true, n) => format!("多い順 · 上位 {shown} / 全 {} 種類", shown + n),
        }),
        View::Column | View::Line | View::Combo | View::Bar | View::Cross => {
            let bucket = bucket.or(p.bucket);
            parts.push(match (bucket, p.bucket) {
                (Some(k), Some(_)) => k.label().to_string(),
                (Some(k), None) => format!("{}（自動）", k.label()),
                (None, _) => "区切りは自動".into(),
            });
            if let Some(t) = through {
                parts.push(format!("最後は {} まで", gb_core::time::short(t, t)));
            }
        }
        View::Table => parts.push("新しい順".into()),
        View::Scatter => parts.push("1 点が 1 行".into()),
        // 分布: 山の真ん中（平均）と広がり（標準偏差）を言葉でも（形だけでは数が読めない）
        View::Hist => match out {
            Some(Out::Hist(h)) if h.n > 0 => {
                let f = gb_core::fmt::number;
                parts.push(format!("平均 {} · ばらつき（σ）{} · 範囲 {}〜{}", f(h.mean), f(h.sd), f(h.min), f(h.max)));
                if h.blank > 0 {
                    parts.push(format!("値の空いた {} 行は除く", gb_core::fmt::grouped(h.blank as f64, 0)));
                }
            }
            _ => parts.push("区切りごとの行の数".into()),
        },
        View::Gantt => {
            let scale = match (out, p.bucket) {
                (Some(Out::Gantt(g)), None) => format!("目盛り: {}（自動）", g.bucket.scale_label()),
                (_, Some(k)) => format!("目盛り: {}", k.scale_label()),
                _ => "目盛りは自動".into(),
            };
            if let (Some(a), Some(z)) = (&p.start, &p.end) {
                parts.push(format!("{a} → {z}"));
            }
            parts.push(scale);
        }
        View::Slicer => parts.push(match (counted, rest) {
            (true, n) if n > 0 => format!("多い順 · 上位 {shown} / 全 {} 種類 · 押して絞る", shown + n),
            (true, _) => format!("全 {shown} 種類 · 押して絞る（いくつでも）"),
            _ => "押して絞る".into(),
        }),
    }
    match (&p.split, p.view) {
        (Some(sp), View::Combo) => parts.push(format!("積み上げ: {sp}")),
        (Some(sp), v) if v != View::Cross && v.can_split() => parts.push(format!("色分け: {sp}")),
        _ => {}
    }
    // 複合グラフ: どの線を右の目盛りで読むか（目盛りを読み違えない）
    if let Some(Out::Combo(x)) = out {
        let right: Vec<&str> = x.lines.iter().filter(|l| l.right).map(|l| l.name.as_str()).collect();
        if !right.is_empty() {
            parts.push(format!("右の目盛り: {}", right.join("・")));
        }
    }
    if !p.filters.is_empty() {
        parts.push(p.filters.iter().map(|f| f.label()).collect::<Vec<_>>().join("・"));
    }
    // 見出しを自分で付けたときだけ、何を数えているかを添える（見出しが同じ言葉なら、くり返さない）
    let measure = p.measure.label_with(yes_no);
    if !p.title.trim().is_empty() && !matches!(p.view, View::Table | View::Gantt) && !p.title.contains(&measure) {
        parts.push(measure);
    }
    parts.join(" · ")
}

/// パネルの幅（px）がこれより狭いと、見出しの操作は ✎ だけにし（写す・外すは組む欄にもある）、数字の横の小さな推移を出さない。
/// 狭いパネルで字と線が重なったり、見出しが「重…」まで切れたりしないように（読めない物は出さない）。
pub const NARROW_PX: f32 = 280.0;

/// パネルの外にあって、どのパネルにも同じ物（ボードには入れない見方など）。
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    /// 表全体の列の性質（色分けの値の色を、表全体で多い順に決めるため）
    pub stats: &'a [ColumnStat],
    /// ガントを左右へ送った所（パネルごと）
    pub pans: &'a HashMap<u64, Pan>,
    /// 答えが古い（数え直している）
    pub stale: bool,
    /// 期間と絞り込みで残った行の数（0 なら、パネルごとに「データがありません」と言わず、訳と出口を出す）
    pub rows: Option<usize>,
}

/// パネル 1 枚。
/// `size` はパネルの外枠の幅と高さ（px）。引くときに、指について動く札をパネルと同じ大きさにする。
pub fn panel(p: &Panel, out: Option<&Out>, b: &Board, seen: &Seen, editing: bool, size: (f32, f32)) -> AnyElement {
    let Seen { stats, pans, stale, rows } = *seen;
    let order = p.split.as_deref().and_then(|c| stats.iter().find(|s| s.name == c)).map_or(&[][..], |s| s.top.as_slice());
    let id = p.id;
    let narrow = size.0 < NARROW_PX;
    // 低いパネル（1 画面に収めて低くなった）は、小見出しを省き、下の余白を詰める（中身の数字を切らない）。
    // 小見出しの言葉は見出しに指を乗せれば出る
    let short = size.1 < SHORT_PX;
    let head_h = if short { HEAD_H - 16.0 } else { HEAD_H };
    let body_pad = if short { 12.0 } else { 18.0 };
    // 中身の高さ（見出しの帯と余白を除く）。1 画面に収めて低くなったとき、中身を合わせる
    let body_h = size.1 - head_h - body_pad - 2.0 * BORDER;
    // はい/いいえの平均は「◯◯の割合」と呼ぶ（値も % で出す。v0.8.0 で残した名前の食い違い）
    let yes_no = |c: &str| stats.iter().any(|s| s.name == c && s.kind == Kind::Bool);
    let title = p.title_with(&yes_no);
    let drag = PanelDrag::new(id, false, title.clone().into(), size);
    let grip = div()
        .id(("grip", id))
        .relative()
        .flex()
        .flex_1()
        .min_w_0()
        .gap(u(6.))
        .cursor_grab()
        // つかむ印は、見出しの左の余白に重ねて淡くいつも出し、指を乗せると濃くする（引いて動かせると初めてでも気づける。
        // 場所を取ると見出しが中身より右へずれて左の端がそろわないので重ねる。帯のどこでもつかめる）
        .child(
            div()
                .absolute()
                .left(u(-15.))
                .top(u(GRIP_TOP))
                // 乗せたときだけ出す（いつも出ていると、どのカードにも印が並んでうるさい。v0.11.0 の 12 回目の評価）
                .opacity(0.)
                .group_hover("panel", |s| s.opacity(1.))
                .child(icon(Ico::Grip, 13.).text_color(c(pal::FAINT))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    // 数字のパネルは、見出しを控えめにして大きな数を主役にする（見出しと数が同じ強さだと、目が数に止まらない）
                    div()
                        .text_size(u(fs::MD))
                        .font_weight(if p.view == View::Kpi { FontWeight::MEDIUM } else { FontWeight::SEMIBOLD })
                        .text_color(c(if p.view == View::Kpi { pal::SUB } else { pal::TXT }))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(title),
                )
                .when(!short, |d| {
                    d.child(
                        div()
                            .text_size(u(fs::XS))
                            .text_color(c(pal::FAINT))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(subtitle(p, out, &yes_no)),
                    )
                }),
        )
        .tooltip(tip(if short {
            format!("{}\n引いて動かす（矢印キーでも動かせます）", subtitle(p, out, &yes_no))
        } else {
            "引いて動かす（矢印キーでも動かせます）".to_string()
        }));
    // 見出しの帯のどこでも引ける（つかむ所が広いほど押しやすい）。帯の左上はパネルの左上（枠の 1px 内）なので、
    // つかんだ所はパネルの左上からの位置がそのまま分かる（v0.7.0 D1: 指とパネルがずれない）
    let head = div().id(("head", id)).flex().items_start().gap(u(4.)).pl(u(16.)).pr(u(8.)).pt(u(10.)).cursor_grab().child(grip).child(
        div()
            .flex()
            .flex_none()
            // 組み直す印だけは淡くいつも出す（どこを押せば直せるか、初めてでも見つかる）。複製・削除は指を乗せたとき・
            // 組んでいるときだけ（段階的に見せる。データより目立たせない）。組み直すは右の端に固定し、位置が動かない
            .when(!narrow, |d| {
                d.child(
                    btn_icon(("dup", id), Ico::Copy)
                        .when(!editing, |d| d.opacity(0.).group_hover("panel", |s| s.opacity(1.)))
                        .tooltip(tip("複製（同じパネルをすぐ下に作る）"))
                        .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.duplicate_panel(id, cx))),
                )
                .child(
                    btn_icon(("remove", id), Ico::Close)
                        .when(!editing, |d| d.opacity(0.).group_hover("panel", |s| s.opacity(1.)))
                        .tooltip(tip("削除（すぐ下の知らせから元に戻せます）"))
                        .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.remove_panel(id, cx))),
                )
            })
            .child(
                btn_icon(("edit", id), Ico::Edit)
                    .when(!editing, |d| d.opacity(0.).group_hover("panel", |s| s.opacity(1.)))
                    .tooltip(tip("設定（見せ方・数え方・列）"))
                    .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.set_editing(Some(id), cx))),
            ),
    );
    // 期間と絞り込みで 1 行も残らないとき: 推移に 0 の線を引いたり「この期間には」と訳を取り違えたりせず、
    // 何で 0 になったかと、戻す出口を出す（数字のパネルは 0 件と言えば足りるのでそのまま）
    let nothing = rows == Some(0) && p.view != View::Kpi && p.view != View::Slicer;
    let body: AnyElement = match out {
        _ if nothing => no_rows(id, b).into_any_element(),
        None => charts::empty("数えています…").into_any_element(),
        Some(Out::Problem(why)) => problem(id, why).into_any_element(),
        Some(Out::Kpi(k)) => kpi(p, k, b, !narrow, body_h < KPI_TALL).into_any_element(),
        Some(Out::Series { series, ratio }) => match p.view {
            View::Bar => bars(p, series, *ratio, b, body_h, size.1),
            View::Slicer => super::slicer::slicer(p, series, b, body_h, size.1),
            _ => {
                let labels = series.keys.iter().map(|k| k.text(series.bucket)).collect();
                let line = Line {
                    name: p.measure.label(),
                    values: series.values.clone(),
                    color: crate::theme::measure_ink(&p.measure),
                    soft: false,
                };
                let through = series.through.map(|t| gb_core::time::short(t, t));
                charts::trend(
                    SharedString::from(format!("trend-{id}")),
                    Points { labels, lines: vec![line], ratio: *ratio, unit: unit(p).trim().to_string(), through, height: body_h },
                    p.view == View::Line,
                )
            }
        },
        Some(Out::Cross { cross: x, ratio }) => match p.view {
            View::Bar => cross::stacked_bars(p, x, order, *ratio, b, body_h, size),
            View::Column | View::Line => cross::trend(p, x, order, *ratio, b, body_h),
            _ => cross::table(p, x, *ratio, b, p.measure.agg.additive(), body_h, size.1),
        },
        Some(Out::Points(s)) => super::scatter::scatter(p, s, order, b, body_h),
        Some(Out::Combo(x)) => super::combo::combo(p, x, order, b, body_h),
        Some(Out::Gantt(g)) => super::gantt::gantt(p, g, order, b, size, body_h, pans.get(&id).copied().unwrap_or_default()),
        Some(Out::Rows(r)) => table(id, r, body_h).into_any_element(),
        Some(Out::Hist(h)) => {
            let labels = h.edges.iter().take(h.counts.len()).map(|e| gb_core::fmt::grouped(*e, h.digits)).collect();
            let values = h.counts.iter().map(|c| Some(*c as f64)).collect();
            let line = Line { name: "行の数".into(), values, color: crate::theme::measure_ink(&p.measure), soft: false };
            charts::trend(
                SharedString::from(format!("hist-{id}")),
                Points { labels, lines: vec![line], ratio: false, unit: "行".into(), through: None, height: body_h },
                false,
            )
        }
    };
    // パネルのどこを引いても動かせる（見出しだけだと、中身を引いても何も起きず、動かせると気づけない。3 回目の評価）。
    // 押す物（棒・ボタン）は押せばそのまま効き、少し動かしたときだけ引くになる。右下の角は大きさ。
    // 引いた所はパネルの左上からの位置（v0.7.0 D1: 指とパネルがずれない）
    div()
        .id(("card", id))
        .group("panel")
        .on_drag(drag, |d: &PanelDrag, at, _, cx| {
            d.grab.set(Some(at));
            cx.new(|_| Ghost::Panel { title: d.title.clone(), size: d.size })
        })
        .flex()
        .flex_col()
        .size_full()
        .bg(c(pal::PANE))
        .rounded(u(RADIUS_LG))
        .border_1()
        .border_color(if editing { c(pal::ACC) } else { c(pal::LINE2) })
        .shadow(lift(if editing { Lift::Raised } else { Lift::Card }))
        // 指を乗せた面は少し浮く（押せる・引ける面だと、触れる前に分かる。Web の画面と同じ手ざわり）
        .hover(|s| s.border_color(c(pal::LINE)).shadow(lift(Lift::Raised)))
        .overflow_hidden()
        .opacity(if stale { 0.7 } else { 1. })
        .relative()
        .child(head)
        .child(div().flex_1().min_h_0().px(u(16.)).pb(u(body_pad - 6.)).pt(u(6.)).child(body))
        .child(resize_corner(id))
        .into_any_element()
}

/// 右下の角（引くと大きさが変わる）。印は 2 本の斜めの線（よくある「つまめる角」の形）。
fn resize_corner(id: u64) -> impl IntoElement + use<> {
    div()
        .id(("resize", id))
        .absolute()
        .right_0()
        .bottom_0()
        .size(u(CORNER))
        .flex()
        .items_end()
        .justify_end()
        .pr(u(3.))
        .pb(u(1.))
        .cursor_nwse_resize()
        .text_size(u(fs::SM))
        .line_height(relative(1.))
        .text_color(c(pal::REST))
        .opacity(0.)
        .group_hover("panel", |s| s.opacity(1.))
        .hover(|s| s.text_color(c(pal::ACC)))
        .child("◢")
        .tooltip(tip("引いて大きさを変える（Shift+矢印キーでも）"))
        .on_drag(PanelDrag::new(id, true, SharedString::default(), (0., 0.)), |d: &PanelDrag, at, _, cx| {
            // 角の左上は、升の右下から（隙間 + 角の大きさ）だけ内側
            let inset = u(GAP + CORNER);
            d.grab.set(Some(at - point(inset, inset)));
            cx.new(|_| Ghost::None)
        })
}

/// つかむ印の上の位置（見出しの字の中ほど）。
const GRIP_TOP: f32 = 3.0;

/// 見出しの帯の高さ（px。見出し・小見出しの 2 行と上の余白）。
const HEAD_H: f32 = 50.0;
/// パネルの高さがこれより低いと、小見出しを省く（px）。
const SHORT_PX: f32 = 112.0;
/// 数字のパネルの中身がこれより低いと、比べの言葉を数字の横へ置く（下に置くと切れる）。
const KPI_TALL: f32 = 72.0;
/// 横棒 1 本の高さ（px。間を含む）。
pub(super) const BAR_ROW: f32 = 23.0;
/// 横棒 1 本の高さの下限。本数が多いときは、ここまで詰めて全部を見せる（隠れた項目を残さない。v0.10.0）
pub(super) const BAR_ROW_MIN: f32 = 17.0;

/// 右下の角の大きさ（px）。
const CORNER: f32 = 18.0;
/// パネルの枠の太さ（px）。
const BORDER: f32 = 1.0;

/// 引いている物（パネルを動かす・大きさを変える）。
#[derive(Clone)]
pub struct PanelDrag {
    pub id: u64,
    pub resize: bool,
    pub title: SharedString,
    /// パネルの外枠の大きさ（px。指について動く札の大きさ）
    pub size: (f32, f32),
    /// 押した所（動かす: 升の左上から。大きさ: 升の右下から）。引き始めたときに入る。
    /// 最初に届いた指の動きから求めると、速く引いたときにその分だけずれていた（v0.6.2 まで）
    pub grab: Rc<Cell<Option<Point<Pixels>>>>,
}

impl PanelDrag {
    fn new(id: u64, resize: bool, title: SharedString, size: (f32, f32)) -> Self {
        Self { id, resize, title, size, grab: Rc::default() }
    }
}

/// 指について動く物。動かすときはパネルと同じ大きさの淡い札（つかんだ所が指の下に留まる）。
/// 大きさのときは何も出さず、升の上の影で見せる。列を引くときは列の名前の札。
pub enum Ghost {
    None,
    Panel {
        title: SharedString,
        size: (f32, f32),
    },
    /// 列の名前と、つかんだ所（元の物の中の位置）。名前は指の右下に出す（指の下の受け口の言葉を隠さない）
    Label(SharedString, Point<Pixels>),
}

impl Render for Ghost {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let label = |t: SharedString| {
            div()
                .flex()
                .items_center()
                .gap(u(8.))
                .px(u(12.))
                .py(u(8.))
                .rounded(u(8.))
                .bg(c(pal::PANE))
                .border_1()
                .border_color(c(pal::ACC))
                .shadow_lg()
                .cursor_grabbing()
                .text_size(u(fs::MD))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(pal::TXT))
                .child(div().text_color(c(pal::ACC)).child("⠿"))
                .child(t)
        };
        match self {
            Ghost::None => div(),
            // 指の右下に出す（指と同じ高さの受け口の言葉〈1 行〉に重ねない。8 回目の評価）
            Ghost::Label(t, at) => div().pl(at.x + gpui::px(16.)).pt(at.y + gpui::px(20.)).child(label(t.clone())),
            Ghost::Panel { title, size } => div()
                .w(u(size.0))
                .h(u(size.1))
                .rounded(u(10.))
                .border_2()
                .border_color(c(pal::ACC))
                // 地は透かさない（下のパネルの字が透けて重なり、どちらも読めない）
                .bg(c(pal::PANE))
                .opacity(0.92)
                .shadow_lg()
                .cursor_grabbing()
                .pl(u(10.))
                .pt(u(10.))
                .flex()
                .gap(u(6.))
                .text_size(u(fs::MD))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(pal::TXT))
                .child(div().text_color(c(pal::ACC)).child("⠿"))
                .child(title.clone()),
        }
    }
}

fn problem(id: u64, why: &str) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_col()
        .size_full()
        .items_center()
        .justify_center()
        .gap(u(8.))
        .text_size(u(fs::SM))
        .text_color(c(pal::BAD))
        .child(div().text_center().child(why.to_string()))
        .child(
            crate::widgets::btn(("fix", id), "組み直す")
                .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.set_editing(Some(id), cx))),
        )
}

/// 押したときにすること（状態を変える口）。
type Fix = fn(&mut crate::state::AppState, &mut gpui::Context<crate::state::AppState>);

/// 期間と絞り込みで 1 行も残らないときの中身（訳と出口）。
fn no_rows(id: u64, b: &Board) -> impl IntoElement + use<> {
    let (why, act, fix): (String, &str, Fix) = if b.slicers.is_empty() {
        (format!("{}には行がありません", b.period.label()), "全期間にする", |s, cx| s.set_period(Period::All, cx))
    } else {
        let what: Vec<String> = b.slicers.iter().map(|f| f.label()).collect();
        (format!("絞り込み（{}）に合う行がありません", what.join("・")), "絞り込みを全部外す", |s, cx| {
            s.clear_slicers(cx)
        })
    };
    div()
        .flex()
        .flex_col()
        .size_full()
        .items_center()
        .justify_center()
        .gap(u(8.))
        .text_size(u(fs::SM))
        .text_color(c(pal::SUB))
        .child(div().text_center().child(why))
        .child(crate::widgets::btn(("no-rows", id), act).on_click(move |_, _, cx| state(cx).update(cx, fix)))
}

/// tight: 中身が低い（比べの言葉を数字の横の 1 行へ。小さな推移は出さない）。
fn kpi(p: &Panel, k: &Kpi, b: &Board, wide: bool, tight: bool) -> impl IntoElement + use<> {
    // 小さな推移の線は、数字の横の空いた幅に置く（低いパネルでも。Web のダッシュボードの数字のカードと同じく、
    // 数だけでなく流れも一目で。v0.11.0 の 11 回目の評価）
    let with_spark = k.spark.len() >= 2;
    let delta = match (k.value, k.prev, compare_words(&b.period)) {
        (Some(now), Some(prev), Some(words)) => {
            let arrow = if now > prev {
                "▲"
            } else if now < prev {
                "▼"
            } else {
                "＝"
            };
            let change = if k.ratio {
                Some(format!("{} pt", gb_core::fmt::number(((now - prev).abs() * 1000.0).round() / 10.0)))
            } else {
                gb_core::fmt::percent_change(now, prev).map(|t| t.trim_start_matches(['+', '-', '−']).to_string())
            };
            // 増減（▲ 6.4%）と比べの元（前の 30 日 1,384）を分けて持つ。比べの元が … で切れると、何と比べたかが消える（v0.9.0 V4）
            change.map(|ch| (format!("{arrow} {ch}"), format!("{} {}", words.trim_end_matches("より"), value_text(Some(prev), k.ratio))))
        }
        (_, None, Some(words)) => Some((String::new(), format!("{words}の比べはありません"))),
        // 全期間は前の期間が無い。黙って比べを消すと、ほかの期間との違いが読めない
        (Some(_), _, None) => Some((String::new(), "全期間（比べる前の期間なし）".into())),
        _ => None,
    };
    let exact = k.value.filter(|v| v.abs() >= 10_000.0 && !k.ratio).map(gb_core::fmt::number);
    // 比べの言葉は幅いっぱいの 1 行に置く（小さな推移は数字の横）。比べの元（前の期間とその値）が … で切れないように
    let delta_tip = delta.clone().map(|(ch, from)| {
        let d = format!("{ch}　{from}");
        if k.spark_partial && k.prev.is_some() {
            format!("{d}\n最新の日はまだ途中なので、前の期間も同じ時点までで比べています")
        } else {
            d
        }
    });
    // 数字の吹き出し: 1 万以上なら丸めない数。低くて狭いパネルでは、出せない比べもここに
    let hidden_delta = delta_tip.clone().filter(|_| tight && !wide);
    let num_tip = match (exact.map(|e| format!("{e}{}", unit(p))), hidden_delta) {
        (Some(e), Some(d)) => Some(format!("{e}\n{d}")),
        (e, d) => e.or(d),
    };
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(12.))
                .child(
                    div()
                        .id(("kpi", p.id))
                        .flex()
                        // 大きな数は縮めない（狭いとき先に削るのは比べの言葉。いちばん大事な数が 1 桁に切れていた。v0.10.0）
                        .flex_none()
                        .items_baseline()
                        .gap(u(4.))
                        .text_size(u(fs::KPI))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(pal::TXT))
                        .line_height(relative(1.1))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(value_text(k.value, k.ratio))
                        .child(
                            div()
                                .text_size(u(fs::MD))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(c(pal::SUB))
                                .child(unit(p).trim().to_string()),
                        )
                        .when_some(num_tip, |d, t| d.tooltip(tip(t))),
                )
                .child(div().flex_1().min_w_0().flex().justify_center().when(with_spark, |d| {
                    d.child(div().w_full().max_w(u(120.)).h(u(30.)).child(charts::spark(
                        k.spark.clone(),
                        k.spark_partial,
                        crate::theme::measure_ink(&p.measure),
                    )))
                }))
                // 低いパネル: 増減と比べの元を 2 行で数字の右に（1 行に詰めると比べの元が切れる）。
                // 低くて狭いパネルでは入らないので出さず、数字に指を乗せると出す（「›」だけの切れ端を見せない）
                .when(tight && wide, |d| d.children(delta.clone().map(|(ch, from)| delta_block(ch, from, true))))
                // 狭いとき（設定を開いた間など）も、増減の札だけは残す（比べが消えると読めない。比べの元は吹き出し）
                .when(tight && !wide, |d| {
                    d.children(delta.clone().filter(|(ch, _)| !ch.is_empty()).map(|(ch, _)| delta_block(ch, String::new(), true)))
                }),
        )
        .when(!tight, |d| {
            d.child(
                div()
                    .id(("delta", p.id))
                    .mt_auto()
                    .children(delta.map(|(ch, from)| delta_block(ch, from, false)))
                    .when_some(delta_tip, |d, t| d.tooltip(tip(t))),
            )
        })
}

/// 増減（濃く）と比べの元（控え）。stacked なら 2 行で右寄せ。増減は良し悪しを色で言わない（theme の決め）。
fn delta_block(change: String, from: String, stacked: bool) -> gpui::Div {
    // 増減は小さな札（丸い地）に載せる。色は付けない（良し悪しは数える物で逆になるので、theme の決め）
    let ch = div()
        .when(!change.is_empty(), |d| d.px(u(7.)).py(u(1.)).rounded_full().bg(c(pal::SURFACE)).border_1().border_color(c(pal::LINE2)))
        .text_size(u(fs::SM))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(pal::TXT))
        .whitespace_nowrap()
        .nums()
        .child(change);
    let from = div().text_size(u(fs::XS)).text_color(c(pal::SUB)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(from);
    if stacked {
        div().flex().flex_col().flex_shrink(1.).min_w_0().overflow_hidden().items_end().gap(u(1.)).child(ch).child(from)
    } else {
        div().flex().items_baseline().gap(u(8.)).min_w_0().child(ch).child(from)
    }
}

/// 項目の名前の欄の幅の上限（これより長い名前は … で切り、指を乗せれば全部出る）。
const LABEL_MAX: f32 = 168.0;

/// 項目の名前の欄の幅（いちばん長い名前に合わせる）。
/// 欄を広さの割合で決めると、広いパネルで名前と棒が離れ、どの名前の棒か目で追いにくい（近接の要因）。
pub(super) fn label_width(labels: &[String]) -> f32 {
    let em = labels.iter().map(|l| l.chars().map(|ch| if ch.is_ascii() { 0.62 } else { 1.0 }).sum::<f32>()).fold(0.0, f32::max);
    (em * fs::SM + 6.0).clamp(28.0, LABEL_MAX)
}

/// 項目ごとの横棒（押すと、その値でボードを絞る）。
/// body_h: 中身の高さ（px）。本数が多ければ 1 本を BAR_ROW_MIN まで詰めて全部を見せ、それでも入らなければ、
/// 下に「あと n 本を見る」を出す（押すとパネルが入るだけ伸びる。panel_h はパネルの高さ px で、段の高さを知るため）。
fn bars(p: &Panel, s: &Series, ratio: bool, b: &Board, body_h: f32, panel_h: f32) -> AnyElement {
    if s.keys.is_empty() {
        return charts::empty("この期間にはデータがありません").into_any_element();
    }
    let group = p.group.clone().unwrap_or_default();
    let max = s.values.iter().flatten().cloned().fold(0.0f64, f64::max).max(s.rest.and_then(|r| r.1).unwrap_or(0.0)).max(1e-9);
    let sliced = b.slices(&group);
    let mut names: Vec<String> = s.keys.iter().map(|k| k.text(None)).collect();
    if let Some((n, _)) = s.rest {
        names.push(format!("ほか {n} 件"));
    }
    let label_w = label_width(&names);
    let rows = Rows::fit(names.len(), body_h, BAR_ROW, BAR_ROW_MIN);
    let rh = rows.h;
    let ink = crate::theme::measure_ink(&p.measure);
    let row = |label: String, v: Option<f64>, picked: bool, faded: bool| {
        let frac = (v.unwrap_or(0.0) / max).clamp(0.0, 1.0) as f32;
        let bar = if picked {
            c(pal::PICK)
        } else if faded {
            crate::theme::soft(ink)
        } else {
            c(ink)
        };
        div()
            .flex()
            .items_center()
            .gap(u(8.))
            .h(u(rh - 1.))
            .px(u(4.))
            .rounded(u(4.))
            .child(
                div()
                    .w(u(label_w))
                    .max_w(relative(0.4))
                    .flex_none()
                    .text_size(u(fs::SM))
                    .text_color(if faded { c(pal::FAINT) } else { c(pal::TXT) })
                    .when(picked, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(label),
            )
            // 棒の下に淡い道（全体の幅＝いちばん大きい値）。長さの比べが端からの割合で読める
            .child(
                div()
                    .flex_1()
                    .h(u((rh * 0.42).round().clamp(7.0, 10.0)))
                    .rounded_full()
                    .bg(c(pal::LINE2))
                    .child(div().h_full().w(relative(frac)).min_w(u(4.)).rounded_full().bg(bar)),
            )
            .child(
                div()
                    .w(u(64.))
                    .flex_none()
                    .text_right()
                    .text_size(u(fs::SM))
                    .nums()
                    .text_color(if faded { c(pal::FAINT) } else { c(pal::SUB) })
                    .child(value_text(v, ratio)),
            )
    };
    let mut list = div().flex().flex_col().gap(u(1.));
    for (i, (k, v)) in s.keys.iter().zip(&s.values).enumerate() {
        let label = k.text(None);
        let picked = b.is_picked(&group, &label);
        let (g, l) = (group.clone(), label.clone());
        // 吹き出しは値を先に（Web のグラフの札と同じ）。押すとどうなるかは 2 行目に
        let value = format!("{label}　{}{}", value_text(*v, ratio), unit(p));
        let hint = if picked {
            format!("{value}\n押すと、この絞り込みを外す")
        } else {
            format!("{value}\n押すと、ボード全体をこの値で絞る（もう 1 度押すと外す）")
        };
        list = list.child(
            row(label, *v, picked, sliced && !picked)
                .id(("bar", p.id * 1000 + i as u64))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(pal::ACC, 0.06)))
                .tooltip(tip(hint))
                .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.toggle_value(&g, &l, cx))),
        );
    }
    if let Some((n, v)) = s.rest {
        list = list.child(
            row(format!("ほか {n} 件"), v, false, true)
                .id(("rest", p.id))
                .tooltip(tip("多い順に入らなかった項目の合計（本数は組む欄から変えられます）")),
        );
    }
    rows.show(("bars", p.id), list, p, panel_h, "本")
}

/// 行（棒・明細の行）を、パネルの中にまるごと入るだけ見せる決め（半分に切れた行を見せない）。
/// 1 行の高さは、ふだん full。入りきらなければ min まで詰めて全部を見せ、それでも入らなければ、下に「あと n 行を見る」を出す
/// （押すと、パネルが全部入る高さまで伸びる）。横棒・色分けの横棒・明細で同じにする（ふるまいが食い違わない）。
pub(super) struct Rows {
    /// 1 行の高さ（px）
    pub h: f32,
    full: f32,
    /// まるごと入る行の数と、入らない行の数
    fit: usize,
    more: Option<usize>,
}

impl Rows {
    pub fn fit(total: usize, body_h: f32, full: f32, min: f32) -> Rows {
        let h = (body_h / total.max(1) as f32).clamp(min, full);
        let fit = (body_h / h).floor().max(1.0) as usize;
        let more = (total > fit).then(|| total + 1 - fit);
        Rows { h, full, fit, more }
    }

    /// 送れる入れ物に入れた行と、入らないときの「あと n {word}を見る」。
    pub fn show(self, id: (&'static str, u64), list: impl IntoElement, p: &Panel, panel_h: f32, word: &'static str) -> AnyElement {
        let Rows { h, full, fit, more } = self;
        let px_per_row = px_per_row(p, panel_h);
        let pid = p.id;
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .id(id)
                    .when_some(more, |d, _| d.h(u(fit.saturating_sub(1).max(1) as f32 * h)))
                    .when(more.is_none(), |d| d.flex_1())
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(list),
            )
            .children(more.map(|n| more_button(id.0, pid, n, word, ((n as f32 * full) / px_per_row).ceil() as u16, h.max(20.))))
            .into_any_element()
    }
}

/// パネルの 1 段が何 px か（入りきらない分を見せるのに要る段を数える）。
pub(super) fn px_per_row(p: &Panel, panel_h: f32) -> f32 {
    p.at.map_or(gb_core::layout::ROW_PX, |r| panel_h / r.h.max(1) as f32)
}

/// 入りきらない行の数と「あと n {word}を見る」。押すと、パネルを grow 段伸ばす（横棒・明細・ガントで同じ形）。
pub(super) fn more_button(key: &'static str, pid: u64, n: usize, word: &'static str, grow: u16, h: f32) -> impl IntoElement {
    div()
        .id((key, pid + 1_000_000_000))
        .flex_none()
        .flex()
        .items_center()
        .gap(u(4.))
        .h(u(h))
        .px(u(4.))
        .rounded(u(4.))
        .cursor_pointer()
        .text_size(u(fs::XS))
        .text_color(c(pal::ACC))
        .hover(|s| s.bg(alpha(pal::ACC, 0.08)))
        .child(icon(Ico::Fit, 12.0).text_color(c(pal::ACC)))
        .child(format!("あと {n} {word}を見る"))
        .tooltip(tip("パネルを、全部が入る高さまで伸ばします（中を下へ送っても見えます）"))
        .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.grow_panel(pid, grow, cx)))
}

/// 明細（新しい順。数は右寄せの等幅）。
fn table(id: u64, r: &gb_core::eval::Rows, body_h: f32) -> impl IntoElement + use<> {
    let numeric: Vec<bool> = r.columns.iter().map(|(_, k)| k.is_numeric()).collect();
    let cell = |text: String, num: bool, head: bool| {
        div()
            .flex_1()
            .min_w(u(72.))
            .px(u(8.))
            .whitespace_nowrap()
            .overflow_hidden()
            .text_ellipsis()
            .when(num, |d| d.text_right().nums())
            .when(head, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(c(pal::SUB)))
            .child(text)
    };
    // 見出しの行は淡い地の帯（Web の表と同じ。中身の行と見分けやすい）、行は指を乗せると色が付く
    let header = div().flex().h(u(28.)).items_center().rounded(u(6.)).bg(c(pal::SURFACE)).text_size(u(fs::SM)).children(
        r.columns.iter().zip(&numeric).map(|((n, k), &num)| {
            let mark = match k {
                Kind::Time => "時 ",
                _ => "",
            };
            cell(format!("{mark}{n}"), num, true)
        }),
    );
    // 行はまるごと入る数だけの高さにする（最後の行が半分だけ見えない。続きは中で送る）。見出し 29px・下の言葉 24px を除く
    const ROW_H: f32 = 26.0;
    let whole = ((body_h - 29.0 - 24.0) / ROW_H).floor().max(1.0);
    let rows =
        div().id(("rows", id)).h(u(whole * ROW_H)).flex_none().overflow_y_scroll().children(r.cells.iter().enumerate().map(|(i, row)| {
            div()
                .id(("row", id * 100_000 + i as u64))
                .flex()
                .h(u(ROW_H))
                .items_center()
                .text_size(u(fs::SM))
                .text_color(c(pal::TXT))
                .border_b_1()
                .border_color(c(pal::LINE2))
                .hover(|s| s.bg(alpha(pal::ACC, 0.05)))
                .children(row.iter().zip(&numeric).map(|(t, &num)| cell(t.clone(), num, false)))
        }));
    let foot = if r.total > r.cells.len() {
        format!("新しい順に {} 行を表示（全部で {} 行）", r.cells.len(), gb_core::fmt::grouped(r.total as f64, 0))
    } else {
        format!("{} 行", gb_core::fmt::grouped(r.total as f64, 0))
    };
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header)
        .child(rows)
        .child(div().pt(u(6.)).text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(foot))
}

/// パネルの間の隙間（升の段の高さ gb_core::layout::ROW_PX に含む）。
pub const GAP: f32 = 14.0;

#[cfg(test)]
mod tests {
    use super::*;
    use gb_core::board::{Period, SourceRef};
    use gb_core::time::parse;

    fn board_and_out(top: usize) -> (Board, gb_core::eval::BoardOut) {
        let t = gb_core::sample::table(3000, parse("2026-10-02 12:00").unwrap());
        let mut b = gb_core::suggest::auto_board(
            &SourceRef { path: "見本.sqlite3".into(), table: t.name.clone() },
            &t,
            &gb_core::profile::profile(&t),
        );
        b.period = Period::Last { days: 30 };
        for p in b.panels.iter_mut().filter(|p| p.view == View::Bar) {
            p.top = top;
        }
        let o = gb_core::eval::eval(&t, &b);
        (b, o)
    }

    fn sub_of(b: &Board, o: &gb_core::eval::BoardOut, pick: impl Fn(&Panel) -> bool) -> String {
        let p = b.panels.iter().find(|p| pick(p)).unwrap();
        subtitle(p, o.panels.iter().find(|(id, _)| *id == p.id).map(|(_, o)| o), &|_| false)
    }

    /// 控えの言葉は、見えている物と合う（8 種類しかないのに「10 件」と書かない）。
    #[test]
    fn bar_subtitle_says_how_many_are_shown() {
        let (b, o) = board_and_out(10);
        let s = sub_of(&b, &o, |p| p.group.as_deref() == Some("設備"));
        assert!(s.contains("全 8 種類"), "{s}");
        let (b, o) = board_and_out(5);
        let s = sub_of(&b, &o, |p| p.group.as_deref() == Some("設備"));
        assert!(s.contains("上位 5") && s.contains("全 8 種類"), "{s}");
    }

    /// 推移の控えは、実際の区切り（日ごと など）と、最後の区切りが途中ならその時刻を言う。
    #[test]
    fn trend_subtitle_names_the_bucket_and_the_partial_end() {
        let (b, o) = board_and_out(10);
        let s = sub_of(&b, &o, |p| p.view == View::Column);
        assert!(s.contains("日ごと"), "{s}");
        assert!(s.contains("10/2") && s.contains("まで"), "{s}");
    }

    /// 項目の名前の欄は名前の長さに合わせる（名前と棒が離れない。近いもの同士がまとまって見える）。
    #[test]
    fn label_column_fits_the_names() {
        let short: Vec<String> = ["CR1", "SL2", "ANF2"].map(String::from).into();
        let long: Vec<String> = ["スリット", "テンションレベラー"].map(String::from).into();
        let (ws, wl) = (label_width(&short), label_width(&long));
        assert!(ws <= 56.0, "短い名前の欄 {ws}px");
        assert!((9.0 * fs::SM..=LABEL_MAX).contains(&wl), "長い名前の欄 {wl}px");
        assert_eq!(label_width(&["とても長い名前がずっと続いていくような項目の名前".to_string()]), LABEL_MAX);
    }
}
