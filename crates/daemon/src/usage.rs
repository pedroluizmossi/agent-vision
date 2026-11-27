//! Consumo de memória e CPU do daemon e dos serviços (`GET /api/usage`).
//!
//! # Regras
//!
//! - **Sob demanda, sem laço em segundo plano.** A medição só acontece quando alguém pede a rota. O
//!   resultado fica guardado por [`CACHE_TTL`] (vários clientes ou abas não varrem `/proc` a cada pedido)
//!   e é refeito antes disso só se o conjunto de serviços com processo mudou (um serviço parado some da
//!   resposta na hora). O lock do estado fica preso durante a varredura, então pedidos simultâneos
//!   esperam o primeiro e reaproveitam o resultado. Ninguém pedindo, o daemon não gasta nada.
//! - **O que se mede.** Por processo: memória residente (RSS, em bytes) e tempo de CPU acumulado
//!   (usuário + sistema, sem o dos filhos já esperados, que seria contado duas vezes). Por serviço: a
//!   soma de todos os processos do grupo (PGID = PID do serviço, ver `crate::service`) e quantos são.
//!   Do daemon: só o próprio processo. Os PIDs e PGIDs vêm só do estado do daemon
//!   (`Services::processes`), nunca do cliente.
//! - **CPU** em porcentagem de um núcleo (100 = um núcleo inteiro; passa de 100 com vários): a diferença
//!   de tempo de CPU entre esta amostra e a anterior dividida pelo tempo de relógio entre elas. Vem
//!   `null` na primeira amostra, quando o grupo é novo (serviço que subiu ou reiniciou depois da amostra
//!   anterior) e quando as amostras ficam a menos de [`MIN_INTERVAL`] uma da outra.
//! - **Processos que entram e saem do grupo.** A amostra anterior guarda o tempo de CPU **por PID**, e a
//!   CPU do grupo é a soma das diferenças de cada processo vivo agora: processo que saiu não entra (o
//!   que ele gastou desde a amostra anterior se perde: a conta erra para menos, nunca fica negativa);
//!   processo novo entra com todo o tempo dele, que foi gasto depois da amostra anterior (ele nasceu no
//!   intervalo). Se o tempo de um PID diminuiu, o PID foi reaproveitado por outro processo e conta como
//!   novo. Somar o tempo do grupo inteiro e subtrair daria negativo quando um filho sai.
//! - **Plataformas.** Linux: `/proc/<pid>/stat` de cada processo (só o arquivo `stat`, lido com limite de
//!   tamanho; processo que some no meio é pulado); RSS em páginas × `_SC_PAGESIZE`, tempos em ticks de
//!   `_SC_CLK_TCK`. Sem serviço com processo, só `/proc/<pid do daemon>/stat` é lido. macOS (não há
//!   `/proc`): uma chamada a `/bin/ps -axo pid=,pgid=,rss=,time=` (caminho e argumentos fixos), analisada
//!   por [`parse_ps`]. Outras plataformas: campos `null`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

/// Quanto uma medição vale para os próximos pedidos (com o mesmo conjunto de serviços).
pub const CACHE_TTL: Duration = Duration::from_secs(2);

/// Intervalo mínimo entre duas amostras para calcular a CPU (abaixo disso a conta é só ruído).
pub const MIN_INTERVAL: Duration = Duration::from_millis(100);

/// Um processo numa varredura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    pub pgid: u32,
    pub rss_bytes: u64,
    /// Tempo de CPU acumulado (usuário + sistema), em microssegundos.
    pub cpu_micros: u64,
}

/// Consumo do daemon.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProcessUsage {
    pub rss_bytes: Option<u64>,
    pub cpu_percent: Option<f64>,
}

/// Consumo de um serviço: a soma do grupo de processos.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GroupUsage {
    pub rss_bytes: Option<u64>,
    pub cpu_percent: Option<f64>,
    pub processes: Option<u32>,
}

/// A resposta de `GET /api/usage`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UsageReport {
    pub daemon: ProcessUsage,
    /// Só os serviços com processo, pelo id.
    pub services: BTreeMap<Uuid, GroupUsage>,
    pub sampled_at: DateTime<Utc>,
}

/// Medição com cache e a amostra anterior (para a CPU).
#[derive(Default)]
pub struct Usage {
    state: Mutex<State>,
}

/// Serviços medidos: `(id, pgid)`, ordenados.
type Groups = Vec<(Uuid, u32)>;

#[derive(Default)]
struct State {
    sampler: Sampler,
    /// Quando mediu, para quais serviços (`(id, pgid)` ordenados) e o resultado.
    cached: Option<(Instant, Groups, UsageReport)>,
}

impl Usage {
    /// Consumo do daemon e dos serviços `(id, pgid)`. Bloqueia (lê `/proc` ou roda `ps`): chame fora
    /// das threads do runtime.
    pub fn report(&self, mut services: Groups) -> UsageReport {
        services.sort_unstable();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, key, report)) = &state.cached
            && at.elapsed() < CACHE_TTL
            && *key == services
        {
            return report.clone();
        }
        let daemon_pid = std::process::id();
        let procs = platform::snapshot(daemon_pid, !services.is_empty());
        let now = Instant::now();
        let (daemon, groups) = state.sampler.sample(now, procs.as_deref(), daemon_pid, &services);
        let report = UsageReport { daemon, services: groups, sampled_at: Utc::now() };
        state.cached = Some((now, services, report.clone()));
        report
    }
}

/// Guarda a amostra anterior e calcula a CPU pela diferença (ver as regras no topo).
#[derive(Default)]
struct Sampler {
    prev: Option<Previous>,
}

struct Previous {
    at: Instant,
    /// Tempo de CPU por PID (o daemon e os processos dos grupos medidos).
    cpu: HashMap<u32, u64>,
    /// Grupos medidos: um serviço reiniciado tem outro PGID e conta como novo.
    groups: HashSet<(Uuid, u32)>,
    daemon: bool,
}

impl Sampler {
    fn sample(
        &mut self,
        at: Instant,
        procs: Option<&[Proc]>,
        daemon_pid: u32,
        services: &[(Uuid, u32)],
    ) -> (ProcessUsage, BTreeMap<Uuid, GroupUsage>) {
        let Some(procs) = procs else {
            // Plataforma sem suporte (ou varredura que falhou): tudo `null`.
            self.prev = None;
            let daemon = ProcessUsage { rss_bytes: None, cpu_percent: None };
            let unknown = GroupUsage { rss_bytes: None, cpu_percent: None, processes: None };
            return (daemon, services.iter().map(|(id, _)| (*id, unknown.clone())).collect());
        };
        let prev = self.prev.take();
        let elapsed = prev.as_ref().map(|p| at.saturating_duration_since(p.at)).filter(|d| *d >= MIN_INTERVAL);
        let delta = |proc: &Proc| {
            match prev.as_ref().and_then(|p| p.cpu.get(&proc.pid)) {
                Some(before) if proc.cpu_micros >= *before => proc.cpu_micros - before,
                // PID novo, ou reaproveitado (o tempo diminuiu): tudo foi gasto depois da amostra anterior.
                _ => proc.cpu_micros,
            }
        };
        let percent = |micros: u64, known: bool| {
            elapsed.filter(|_| known).map(|d| round1(micros as f64 / d.as_micros().max(1) as f64 * 100.0))
        };

        let mut next = Previous { at, cpu: HashMap::new(), groups: HashSet::new(), daemon: false };
        let daemon = match procs.iter().find(|p| p.pid == daemon_pid) {
            Some(own) => {
                next.cpu.insert(own.pid, own.cpu_micros);
                next.daemon = true;
                let known = prev.as_ref().is_some_and(|p| p.daemon);
                ProcessUsage { rss_bytes: Some(own.rss_bytes), cpu_percent: percent(delta(own), known) }
            }
            None => ProcessUsage { rss_bytes: None, cpu_percent: None },
        };

        let mut groups = BTreeMap::new();
        for &(id, pgid) in services {
            let members: Vec<&Proc> = procs.iter().filter(|p| p.pgid == pgid).collect();
            if members.is_empty() {
                continue; // O grupo acabou de sair: some da resposta.
            }
            let mut rss = 0u64;
            let mut cpu = 0u64;
            for proc in &members {
                rss = rss.saturating_add(proc.rss_bytes);
                cpu = cpu.saturating_add(delta(proc));
                next.cpu.insert(proc.pid, proc.cpu_micros);
            }
            let known = prev.as_ref().is_some_and(|p| p.groups.contains(&(id, pgid)));
            next.groups.insert((id, pgid));
            groups.insert(
                id,
                GroupUsage {
                    rss_bytes: Some(rss),
                    cpu_percent: percent(cpu, known),
                    processes: Some(u32::try_from(members.len()).unwrap_or(u32::MAX)),
                },
            );
        }
        self.prev = Some(next);
        (daemon, groups)
    }
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Campos de `/proc/<pid>/stat` que interessam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct Stat {
    pgid: u32,
    /// `utime + stime`, em ticks.
    cpu_ticks: u64,
    rss_pages: u64,
}

/// Lê uma linha de `/proc/<pid>/stat`. O nome do processo (campo 2) fica entre parênteses e pode ter
/// espaços e parênteses: os campos seguintes começam depois do **último** `)`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_stat(text: &str) -> Option<Stat> {
    let rest = &text[text.rfind(')')? + 1..];
    // Depois do nome: estado (campo 3) no índice 0, então o campo N fica no índice N - 3.
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let field = |n: usize| fields.get(n - 3).copied();
    let pgid = field(5)?.parse().ok()?;
    let utime: u64 = field(14)?.parse().ok()?;
    let stime: u64 = field(15)?.parse().ok()?;
    // `rss` é `long`: um valor negativo (não deveria acontecer) vira 0.
    let rss: i64 = field(24)?.parse().ok()?;
    Some(Stat { pgid, cpu_ticks: utime.saturating_add(stime), rss_pages: rss.max(0) as u64 })
}

/// Saída de `ps -axo pid=,pgid=,rss=,time=` (macOS): RSS em KiB e tempo de CPU como
/// `[dd-][hh:]mm:ss[.cc]`. Linhas que não seguem o formato são puladas.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_ps(text: &str) -> Vec<Proc> {
    text.lines()
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let pid = cols.next()?.parse().ok()?;
            let pgid = cols.next()?.parse().ok()?;
            let rss_kib: u64 = cols.next()?.parse().ok()?;
            let cpu_micros = parse_cpu_time(cols.next()?)?;
            Some(Proc { pid, pgid, rss_bytes: rss_kib.saturating_mul(1024), cpu_micros })
        })
        .collect()
}

/// `[dd-][hh:]mm:ss[.frac]` em microssegundos.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_cpu_time(text: &str) -> Option<u64> {
    let (days, clock) = match text.split_once('-') {
        Some((d, rest)) => (d.parse::<u64>().ok()?, rest),
        None => (0, text),
    };
    let parts: Vec<&str> = clock.split(':').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let (whole, frac) = parts[parts.len() - 1].split_once('.').unwrap_or((parts[parts.len() - 1], ""));
    let mut secs: u64 = whole.parse().ok()?;
    let mut scale = 60;
    for part in parts[..parts.len() - 1].iter().rev() {
        secs = secs.checked_add(part.parse::<u64>().ok()?.checked_mul(scale)?)?;
        scale *= 60;
    }
    secs = secs.checked_add(days.checked_mul(86_400)?)?;
    let frac = frac.get(..frac.len().min(6)).unwrap_or("");
    let micros = if frac.is_empty() {
        0
    } else {
        if !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        frac.parse::<u64>().ok()? * 10u64.pow(6 - frac.len() as u32)
    };
    secs.checked_mul(1_000_000)?.checked_add(micros)
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{Proc, parse_stat};
    use std::io::Read;

    /// O `stat` tem menos de 1 KiB; o limite só garante que nada grande é lido.
    const STAT_LIMIT: u64 = 4096;

    /// Os processos de `/proc` (todos com `all`; senão só o daemon).
    pub(super) fn snapshot(daemon_pid: u32, all: bool) -> Option<Vec<Proc>> {
        // SAFETY: `sysconf` só lê configuração do sistema.
        let (page, tck) = unsafe { (libc::sysconf(libc::_SC_PAGESIZE), libc::sysconf(libc::_SC_CLK_TCK)) };
        let (page, tck) = (u64::try_from(page).ok().filter(|v| *v > 0)?, u64::try_from(tck).ok().filter(|v| *v > 0)?);
        let read = |pid: u32| -> Option<Proc> {
            let mut text = String::new();
            std::fs::File::open(format!("/proc/{pid}/stat"))
                .ok()?
                .take(STAT_LIMIT)
                .read_to_string(&mut text)
                .ok()?;
            let stat = parse_stat(&text)?;
            Some(Proc {
                pid,
                pgid: stat.pgid,
                rss_bytes: stat.rss_pages.saturating_mul(page),
                cpu_micros: stat.cpu_ticks.saturating_mul(1_000_000) / tck,
            })
        };
        if !all {
            return Some(read(daemon_pid).into_iter().collect());
        }
        let procs = std::fs::read_dir("/proc")
            .ok()?
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
            // Processo que saiu entre a listagem e a leitura: pulado.
            .filter_map(read)
            .collect();
        Some(procs)
    }
}

#[cfg(target_os = "macos")]
mod platform {
    //! Não compilado nem testado no Linux: só chama o `ps`; a análise é [`super::parse_ps`].
    use super::{Proc, parse_ps};
    use std::process::{Command, Stdio};

    pub(super) fn snapshot(_daemon_pid: u32, _all: bool) -> Option<Vec<Proc>> {
        let out = Command::new("/bin/ps")
            .args(["-axo", "pid=,pgid=,rss=,time="])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        out.status.success().then(|| parse_ps(&String::from_utf8_lossy(&out.stdout)))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod platform {
    use super::Proc;

    pub(super) fn snapshot(_daemon_pid: u32, _all: bool) -> Option<Vec<Proc>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_com_nome_que_tem_espacos_e_parenteses() {
        let line = "4242 (java (main) x) S 1 4200 4200 0 -1 4194560 100 0 0 0 250 50 7 3 20 0 30 0 \
                    12345 987654321 2048 18446744073709551615 1 1 0 0 0 0 0 0 0 0 0 0 17 3 0 0\n";
        assert_eq!(parse_stat(line), Some(Stat { pgid: 4200, cpu_ticks: 300, rss_pages: 2048 }));
        assert_eq!(parse_stat("1 (curto) S 0 1"), None);
        assert_eq!(parse_stat("sem parênteses"), None);
    }

    #[test]
    fn saida_do_ps_do_macos() {
        let text = "    1     1  12000   1:02.50\n  500   500 204800  0:00.01\n  501   500   1024 1-02:03:04.5\nlixo\n";
        assert_eq!(
            parse_ps(text),
            vec![
                Proc { pid: 1, pgid: 1, rss_bytes: 12000 * 1024, cpu_micros: 62_500_000 },
                Proc { pid: 500, pgid: 500, rss_bytes: 204800 * 1024, cpu_micros: 10_000 },
                Proc { pid: 501, pgid: 500, rss_bytes: 1024 * 1024, cpu_micros: (86_400 + 7_384) * 1_000_000 + 500_000 },
            ]
        );
        assert_eq!(parse_cpu_time("0:07"), Some(7_000_000));
        assert_eq!(parse_cpu_time("x:07"), None);
        assert_eq!(parse_cpu_time("1:2:3:4"), None);
    }

    fn proc(pid: u32, pgid: u32, rss: u64, cpu_ms: u64) -> Proc {
        Proc { pid, pgid, rss_bytes: rss, cpu_micros: cpu_ms * 1000 }
    }

    #[test]
    fn soma_o_grupo_e_calcula_a_cpu_pela_diferenca() {
        let svc = Uuid::new_v4();
        let mut sampler = Sampler::default();
        let t0 = Instant::now();
        let first = [proc(10, 1, 100, 500), proc(200, 200, 1000, 1000), proc(201, 200, 3000, 2000), proc(300, 300, 9, 0)];
        let (daemon, groups) = sampler.sample(t0, Some(&first), 10, &[(svc, 200)]);
        // Primeira amostra: memória sim, CPU não.
        assert_eq!(daemon, ProcessUsage { rss_bytes: Some(100), cpu_percent: None });
        assert_eq!(groups[&svc], GroupUsage { rss_bytes: Some(4000), cpu_percent: None, processes: Some(2) });

        // 1 s depois: o daemon gastou 100 ms (10%), o grupo 1,5 s (150%: mais de um núcleo).
        let second = [proc(10, 1, 100, 600), proc(200, 200, 1000, 1500), proc(201, 200, 3000, 3000)];
        let (daemon, groups) = sampler.sample(t0 + Duration::from_secs(1), Some(&second), 10, &[(svc, 200)]);
        assert_eq!(daemon.cpu_percent, Some(10.0));
        assert_eq!(groups[&svc].cpu_percent, Some(150.0));

        // O filho que gastou muito sai e entra um novo com 200 ms: nunca negativo, o novo conta inteiro.
        let third = [proc(10, 1, 100, 600), proc(200, 200, 1000, 1600), proc(202, 200, 500, 200)];
        let (_, groups) = sampler.sample(t0 + Duration::from_secs(2), Some(&third), 10, &[(svc, 200)]);
        assert_eq!(groups[&svc], GroupUsage { rss_bytes: Some(1500), cpu_percent: Some(30.0), processes: Some(2) });

        // PID reaproveitado com tempo menor conta como processo novo.
        let fourth = [proc(10, 1, 100, 600), proc(200, 200, 1000, 1600), proc(202, 200, 500, 50)];
        let (_, groups) = sampler.sample(t0 + Duration::from_secs(3), Some(&fourth), 10, &[(svc, 200)]);
        assert_eq!(groups[&svc].cpu_percent, Some(5.0));

        // Serviço reiniciado (outro PGID): grupo novo, CPU `null`; grupo sem processo some.
        let other = Uuid::new_v4();
        let fifth = [proc(10, 1, 100, 600), proc(400, 400, 70, 900)];
        let (_, groups) = sampler.sample(t0 + Duration::from_secs(4), Some(&fifth), 10, &[(svc, 400), (other, 999)]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[&svc], GroupUsage { rss_bytes: Some(70), cpu_percent: None, processes: Some(1) });

        // Amostras coladas demais: sem CPU.
        let (daemon, _) = sampler.sample(t0 + Duration::from_millis(4010), Some(&fifth), 10, &[]);
        assert_eq!(daemon.cpu_percent, None);
    }

    #[test]
    fn plataforma_sem_suporte_devolve_null() {
        let svc = Uuid::new_v4();
        let (daemon, groups) = Sampler::default().sample(Instant::now(), None, 1, &[(svc, 5)]);
        assert_eq!(daemon, ProcessUsage { rss_bytes: None, cpu_percent: None });
        assert_eq!(groups[&svc], GroupUsage { rss_bytes: None, cpu_percent: None, processes: None });
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn mede_o_proprio_processo_no_linux() {
        let usage = Usage::default();
        let report = usage.report(Vec::new());
        assert!(report.daemon.rss_bytes.is_some_and(|b| b > 0), "{report:?}");
        assert_eq!(report.daemon.cpu_percent, None);
        // Dentro do cache: o mesmo resultado.
        assert_eq!(usage.report(Vec::new()), report);
    }
}
