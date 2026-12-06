//! 无头查询基准：`filefound --bench-query`，用于验证过滤性能。
use std::time::Instant;

use crate::config::Config;
use crate::index;

pub(crate) fn run_bench(config: &Config) {
    let cache = Config::cache_path();
    let index = match index::Index::try_load(&cache, config) {
        Some(i) => i,
        None => {
            let i = index::Index::build(config);
            if let Some(p) = cache.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            let _ = i.save(&cache);
            i
        }
    };
    println!("索引文件数: {}", index.len());

    let queries = [
        "a",
        "rs",
        ".rs",
        "config",
        "search",
        "main.rs",
        "zzzzzz",
        "node_modules",
        "MyProgram",
    ];
    let rounds = 30u32;
    let mut filtered: Vec<usize> = Vec::new();

    for q in queries {
        index.filter(&mut filtered, q, ""); // 预热
        let hits = filtered.len();
        let t = Instant::now();
        for _ in 0..rounds {
            index.filter(&mut filtered, q, "");
        }
        let per = t.elapsed().as_secs_f64() * 1000.0 / rounds as f64;
        println!(
            "query {:>14} -> {:>7} 命中  {:>8.3} ms/次",
            format!("{q:?}"),
            hits,
            per
        );
    }
}
