//! Estimativa de custo e duração de uma tarefa a partir das tarefas parecidas já terminadas
//! (`GET /api/stats/estimate`).

use serde::{Deserialize, Serialize};

/// Mínimo de tarefas para uma estimativa valer; abaixo disso o critério é relaxado.
pub const MIN_SAMPLES: usize = 3;
/// Quantos dias para trás entram na conta.
pub const WINDOW_DAYS: i64 = 90;
/// Máximo de tarefas (as mais recentes) por estimativa.
pub const MAX_SAMPLES: usize = 200;

/// Critério que gerou a estimativa, do mais específico ao mais amplo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum EstimateBasis {
    /// Tarefas do mesmo preset.
    Preset,
    /// Tarefas do mesmo agent com o mesmo modelo.
    Model,
    /// Tarefas do mesmo agent.
    Agent,
}

/// Uma tarefa terminada (concluída ou com falha) que entra na conta.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EstimateSample {
    pub completed: bool,
    pub cost_usd: Option<f64>,
    /// Gasto mais equivalente em API (o consumo, ver [`crate::cost`]); `None` sem nenhum dos dois.
    pub consumed_usd: Option<f64>,
    pub duration_s: Option<f64>,
}

/// Custo e duração típicos. Os valores são `None` quando nenhuma tarefa da conta os informa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskEstimate {
    pub basis: EstimateBasis,
    /// Quantas tarefas entraram na conta.
    pub samples: u64,
    pub cost_p50: Option<f64>,
    pub cost_p90: Option<f64>,
    /// Os mesmos percentis com o equivalente em API somado ao gasto: é o que o app mostra quando
    /// o custo exibido inclui as assinaturas.
    pub consumed_p50: Option<f64>,
    pub consumed_p90: Option<f64>,
    pub duration_p50_s: Option<f64>,
    pub duration_p90_s: Option<f64>,
    /// Fração das tarefas concluídas com sucesso, de 0 a 1.
    pub success_rate: Option<f64>,
}

impl TaskEstimate {
    pub fn from_samples(basis: EstimateBasis, samples: &[EstimateSample]) -> Self {
        let valid = |c: &f64| c.is_finite() && *c >= 0.0;
        let mut costs: Vec<f64> = samples.iter().filter_map(|s| s.cost_usd).filter(valid).collect();
        let mut consumed: Vec<f64> = samples.iter().filter_map(|s| s.consumed_usd).filter(valid).collect();
        let mut durations: Vec<f64> =
            samples.iter().filter_map(|s| s.duration_s).filter(|d| d.is_finite() && *d >= 0.0).collect();
        let completed = samples.iter().filter(|s| s.completed).count();
        Self {
            basis,
            samples: samples.len() as u64,
            cost_p50: percentile(&mut costs, 0.5),
            cost_p90: percentile(&mut costs, 0.9),
            consumed_p50: percentile(&mut consumed, 0.5),
            consumed_p90: percentile(&mut consumed, 0.9),
            duration_p50_s: percentile(&mut durations, 0.5),
            duration_p90_s: percentile(&mut durations, 0.9),
            success_rate: (!samples.is_empty()).then_some(completed as f64 / samples.len() as f64),
        }
    }
}

/// Percentil `p` (0 a 1) com interpolação linear entre os vizinhos. `None` sem valores.
pub fn percentile(values: &mut [f64], p: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let rank = p.clamp(0.0, 1.0) * (values.len() - 1) as f64;
    let (low, high) = (rank.floor() as usize, rank.ceil() as usize);
    Some(values[low] + (values[high] - values[low]) * (rank - low as f64))
}

/// Tenta cada critério em ordem e fica com o primeiro que tiver amostras suficientes. Se nenhum
/// tiver, devolve o último tentado (com `samples` abaixo de [`MIN_SAMPLES`]). `None` sem critérios.
pub fn relax<E>(
    levels: &[EstimateBasis],
    mut load: impl FnMut(EstimateBasis) -> Result<Vec<EstimateSample>, E>,
) -> Result<Option<TaskEstimate>, E> {
    let mut last = None;
    for &basis in levels {
        let estimate = TaskEstimate::from_samples(basis, &load(basis)?);
        if estimate.samples as usize >= MIN_SAMPLES {
            return Ok(Some(estimate));
        }
        last = Some(estimate);
    }
    Ok(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(completed: bool, cost: f64, duration: f64) -> EstimateSample {
        EstimateSample { completed, cost_usd: Some(cost), consumed_usd: Some(cost), duration_s: Some(duration) }
    }

    #[test]
    fn percentis_interpolam_entre_vizinhos() {
        assert_eq!(percentile(&mut [], 0.5), None);
        assert_eq!(percentile(&mut [7.0], 0.9), Some(7.0));
        assert_eq!(percentile(&mut [4.0, 1.0, 3.0, 2.0], 0.5), Some(2.5));
        let mut values: Vec<f64> = (1..=10).map(f64::from).collect();
        assert!((percentile(&mut values, 0.9).unwrap() - 9.1).abs() < 1e-9);
        assert_eq!(percentile(&mut values, 1.0), Some(10.0));
    }

    #[test]
    fn estimativa_ignora_valores_ausentes_e_conta_sucesso() {
        let samples = [
            sample(true, 0.2, 60.0),
            sample(true, 0.4, 120.0),
            sample(false, 1.0, 600.0),
            EstimateSample { completed: true, cost_usd: None, consumed_usd: None, duration_s: None },
            // Assinatura: sem gasto, só equivalente em API.
            EstimateSample { completed: true, cost_usd: None, consumed_usd: Some(2.0), duration_s: None },
        ];
        let e = TaskEstimate::from_samples(EstimateBasis::Agent, &samples);
        assert_eq!(e.samples, 5);
        assert_eq!(e.cost_p50, Some(0.4));
        assert!((e.cost_p90.unwrap() - 0.88).abs() < 1e-9);
        assert_eq!(e.consumed_p50, Some(0.7));
        assert_eq!(e.duration_p50_s, Some(120.0));
        assert_eq!(e.success_rate, Some(0.8));

        let empty = TaskEstimate::from_samples(EstimateBasis::Model, &[]);
        assert_eq!((empty.samples, empty.cost_p50, empty.success_rate), (0, None, None));
    }

    #[test]
    fn relaxa_ate_ter_amostras_suficientes() {
        let few = vec![sample(true, 1.0, 1.0); 2];
        let enough = vec![sample(true, 1.0, 1.0); 3];
        let levels = [EstimateBasis::Preset, EstimateBasis::Model, EstimateBasis::Agent];

        let mut tried = Vec::new();
        let e = relax::<()>(&levels, |b| {
            tried.push(b);
            Ok(if b == EstimateBasis::Model { enough.clone() } else { few.clone() })
        })
        .unwrap()
        .unwrap();
        assert_eq!(e.basis, EstimateBasis::Model);
        assert_eq!(tried, vec![EstimateBasis::Preset, EstimateBasis::Model]);

        // O primeiro critério com dados basta.
        let e = relax::<()>(&levels, |_| Ok(enough.clone())).unwrap().unwrap();
        assert_eq!(e.basis, EstimateBasis::Preset);

        // Nenhum basta: fica o último, com poucas amostras.
        let e = relax::<()>(&levels, |_| Ok(few.clone())).unwrap().unwrap();
        assert_eq!((e.basis, e.samples), (EstimateBasis::Agent, 2));

        assert_eq!(relax::<()>(&[], |_| Ok(enough.clone())).unwrap(), None);
    }
}
