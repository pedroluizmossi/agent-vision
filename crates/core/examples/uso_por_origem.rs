//! Dá origem ao uso de uma cópia do banco e confere que nenhum total mudou:
//! `cargo run -p av-core --example uso_por_origem -- <cópia.db>`. Nunca passe o banco em uso. Lê os arquivos das sessões, sem gravar neles.
use std::time::Instant;

use anyhow::{Context, Result};
use av_core::store::{HistoryFilter, HistorySource};
use av_core::{Manager, Store};

/// A fonte, as linhas, os tokens de entrada e de saída, o gasto e o equivalente em API.
type Totals = (String, u64, u64, u64, f64, f64);

/// Os totais de cada fonte, pelo uso agregado que as telas mostram.
fn totals(manager: &Manager) -> Result<Vec<Totals>> {
    let mut out = Vec::new();
    for (name, source) in [("tarefas", HistorySource::Tasks), ("sessões", HistorySource::Sessions)] {
        let filter = HistoryFilter { source, ..Default::default() };
        let history = manager.usage_history(&filter)?;
        let by = |pick: fn(&av_core::store::UsageOriginSpend) -> f64| history.by_origin.iter().map(pick).sum::<f64>();
        let rows = manager.durable_usage(&filter)?;
        out.push((name.to_owned(), history.coverage.iter().map(|c| c.measured).sum(), rows.iter().map(|r| r.tokens_in).sum(), rows.iter().map(|r| r.tokens_out).sum(),
            rows.iter().map(|r| r.cost_usd).sum(), rows.iter().map(|r| r.api_equivalent_usd).sum()));
        println!("{name}: por origem somam {} de entrada, {} de saída, US$ {:.4} gastos e US$ {:.4} de equivalente", by(|o| o.tokens_in as f64), by(|o| o.tokens_out as f64),
            by(|o| o.spent_usd.unwrap_or_default()), by(|o| o.api_equivalent_usd.unwrap_or_default()));
        for o in &history.by_origin {
            println!("  {}: {} linha(s), {} de entrada, US$ {:.2}", o.origin.map_or("ausente", |o| o.as_str()), o.observations, o.tokens_in, o.api_equivalent_usd.unwrap_or_default());
        }
    }
    Ok(out)
}

fn main() -> Result<()> {
    let path = std::env::args().nth(1).context("diga o caminho da cópia do banco")?;
    let manager = Manager::with_binaries(Store::open(std::path::Path::new(&path))?, Default::default())?;
    let before = totals(&manager)?;
    let start = Instant::now();
    println!("{} linha(s) ganharam origem em {:?}", manager.backfill_usage_origin()?, start.elapsed());
    let after = totals(&manager)?;
    for (b, a) in before.iter().zip(&after) {
        println!("{}: antes {b:?}\n  depois {a:?}", b.0);
    }
    anyhow::ensure!(before == after, "os totais mudaram");
    for source in [HistorySource::Tasks, HistorySource::Sessions] {
        let sum = |origin: &str| -> Result<(u64, u64, u64)> {
            let filter = HistoryFilter { source, origin: origin.parse().map_err(anyhow::Error::msg)?, ..Default::default() };
            let (history, rows) = (manager.usage_history(&filter)?, manager.durable_usage(&filter)?);
            Ok((history.coverage.iter().map(|c| c.measured).sum(), rows.iter().map(|r| r.tokens_in).sum(), rows.iter().map(|r| r.tokens_out).sum()))
        };
        let (all, picked) = (sum("")?, sum("user,agent,workflow,automation,plugin,system,unknown")?);
        anyhow::ensure!(all == picked, "com todas as origens no filtro: {picked:?}, e sem filtro: {all:?}");
    }
    println!("totais iguais");
    Ok(())
}
