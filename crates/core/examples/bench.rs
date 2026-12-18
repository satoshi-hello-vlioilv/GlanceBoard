//! 速さの物差し（docs/DESIGN.md「速さの目標と測り方」）。
//!
//!     cargo run --release -p glanceboard-core --example bench -- [行数,...]   （既定 100000,1000000）
//!
//! 見本と同じ形の作り物の表を、行数を変えて作り、次の時間を測る（各 5 回の中央値）。
//! - 読み込み: Parquet・SQLite のファイルを表にする（列の性質を調べるまで）
//! - 数える: ボード全体（最初に組むボード）を、期間を替えて・値で絞って数える
//! - つなぐ: 設備マスタを「設備」で・合金別の目標を「設備と合金」で横につなぐ・同じ表を縦につなぐ（行は 2 倍になる）
//!
//! 目標を超えた物には ✗ を付け、--check なら 1 つでも超えると 1 で終わる（CI で速さが落ちたのに気付く）。

use gb_core::board::Period;
use gb_core::{combine, eval, load, profile, sample, suggest};
use std::time::{Duration, Instant};

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn time<T>(n: usize, mut f: impl FnMut() -> T) -> Duration {
    median(
        (0..n)
            .map(|_| {
                let t = Instant::now();
                std::hint::black_box(f());
                t.elapsed()
            })
            .collect(),
    )
}

/// 目標（行数あたりで決める。100 万行を基準に比例）。
struct Goal {
    name: &'static str,
    per_million: Duration,
}

const GOALS: [Goal; 7] = [
    Goal { name: "Parquet を開く", per_million: Duration::from_millis(1500) },
    Goal { name: "SQLite を開く", per_million: Duration::from_millis(3000) },
    Goal { name: "ボードを数える", per_million: Duration::from_millis(100) },
    Goal { name: "値で絞って数える", per_million: Duration::from_millis(100) },
    Goal { name: "横につなぐ", per_million: Duration::from_millis(100) },
    Goal { name: "2 列で横につなぐ", per_million: Duration::from_millis(150) },
    Goal { name: "縦につなぐ", per_million: Duration::from_millis(300) },
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let check = args.iter().any(|a| a == "--check");
    let sizes: Vec<usize> = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map(|s| s.split(',').filter_map(|x| x.replace('_', "").parse().ok()).collect())
        .unwrap_or_else(|| vec![100_000, 1_000_000]);
    let dir = std::env::temp_dir().join(format!("gb-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let end = gb_core::time::parse("2026-12-18 08:00").unwrap();
    let mut over = 0;
    println!("{:>10}  {:<18} {:>10} {:>10}", "行", "測った物", "かかった", "目標");
    for &n in &sizes {
        let pq = dir.join(format!("b{n}.parquet"));
        let db = dir.join(format!("b{n}.sqlite3"));
        sample::write_parquet(&pq, n, end).unwrap();
        sample::write_sqlite(&db, n, end).unwrap();
        let open = |p: &std::path::Path, t: &str| {
            let t = load::load(p, t).unwrap();
            let s = profile::profile(&t);
            (t, s)
        };
        let reps = if n > 2_000_000 { 3 } else { 5 };
        let t_pq = time(reps, || open(&pq, &load::stem(&pq)));
        let t_db = time(reps, || open(&db, sample::TABLE));
        let (t, stats) = open(&pq, &load::stem(&pq));
        let src = gb_core::board::SourceRef { path: pq.clone(), table: t.name.clone() };
        let mut b = suggest::auto_board(&src, &t, &stats);
        let t_eval = time(reps, || {
            let mut s = 0;
            for p in [Period::Last { days: 7 }, Period::Last { days: 30 }, Period::All] {
                b.period = p;
                s += eval::eval(&t, &b).rows;
            }
            s
        }) / 3;
        b.period = Period::Last { days: 30 };
        b.toggle_value("設備", "SL2");
        b.toggle_value("合金", "A1100");
        let t_slice = time(reps, || eval::eval(&t, &b).rows);
        let master = load::load(&db, "設備マスタ").unwrap();
        let t_join = time(reps, || combine::join(&t, &master, &[("設備", "設備")]).unwrap().0.rows);
        let goals = load::load(&db, "合金別の目標").unwrap();
        let t_join2 = time(reps, || combine::join(&t, &goals, &[("設備", "設備"), ("合金", "合金")]).unwrap().0.rows);
        let t_append = time(reps, || combine::append(&t, &t, &t.name).unwrap().rows);
        for (g, d) in GOALS.iter().zip([t_pq, t_db, t_eval, t_slice, t_join, t_join2, t_append]) {
            let goal = g.per_million.mul_f64((n as f64 / 1e6).max(0.1));
            let ok = d <= goal;
            if !ok {
                over += 1;
            }
            println!(
                "{:>10}  {:<18} {:>8.1}ms {:>8.1}ms {}",
                n,
                g.name,
                d.as_secs_f64() * 1e3,
                goal.as_secs_f64() * 1e3,
                if ok { "✓" } else { "✗" }
            );
        }
        let _ = std::fs::remove_file(&pq);
        let _ = std::fs::remove_file(&db);
    }
    let _ = std::fs::remove_dir_all(&dir);
    if check && over > 0 {
        eprintln!("目標を超えた物が {over} 件あります");
        std::process::exit(1);
    }
}
