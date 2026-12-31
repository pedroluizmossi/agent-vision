//! Detalhamento de memória do app desktop por papel de processo (principal, renderer, GPU e auxiliares).
//!
//! No Linux, lê `/proc/<pid>/smaps_rollup` da árvore de processos do próprio executável (excluindo
//! plugins, agents e serviços iniciados pelo daemon embutido) para somar o PSS real sem contar
//! `libcef.so` e drivers compartilhados várias vezes. No Windows, usa `process_family` + `process_usage`
//! (`WorkingSet`), com o mesmo filtro pelo executável. Essa conta só roda sob demanda, pela aba **Configurações → Sistema**;
//! a de todo minuto, do log (`crate::logs`), é a de [`processes`], que não percorre a memória do processo.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BucketKind {
    Main,
    Renderer,
    Gpu,
    Helper,
}

impl BucketKind {
    const ALL: [Self; 4] = [Self::Main, Self::Renderer, Self::Gpu, Self::Helper];

    const fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Renderer => "renderer",
            Self::Gpu => "gpu",
            Self::Helper => "helper",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryBucket {
    pub kind: &'static str,
    pub processes: u32,
    /// No Linux, PSS real (proporcional); no Windows, WorkingSet (RSS).
    pub pss_bytes: u64,
    pub rss_bytes: u64,
    /// Heap / memória anônima proporcional (Linux `Pss_Anon`).
    pub anon_bytes: Option<u64>,
    /// Executáveis e bibliotecas mapeadas proporcionais (Linux `Pss_File`, ex.: `libcef.so`).
    pub file_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppMemoryBreakdown {
    /// `true` quando `pssBytes` é PSS real (Linux); `false` no Windows (RSS/WorkingSet).
    pub has_pss: bool,
    pub embedded_daemon: bool,
    pub total_pss_bytes: u64,
    pub total_rss_bytes: u64,
    pub processes: u32,
    pub buckets: Vec<MemoryBucket>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Sample {
    kind: Option<BucketKind>,
    rss_bytes: u64,
    pss_bytes: u64,
    anon_bytes: Option<u64>,
    file_bytes: Option<u64>,
}

fn aggregate(samples: &[Sample], has_pss: bool, embedded_daemon: bool) -> AppMemoryBreakdown {
    let mut buckets = Vec::new();
    let mut total_pss = 0u64;
    let mut total_rss = 0u64;
    let mut total_procs = 0u32;

    for kind in BucketKind::ALL {
        let mut processes = 0u32;
        let mut pss = 0u64;
        let mut rss = 0u64;
        let mut anon = 0u64;
        let mut file = 0u64;
        let mut any_anon = false;
        let mut any_file = false;
        for sample in samples.iter().filter(|s| s.kind == Some(kind)) {
            processes += 1;
            pss = pss.saturating_add(sample.pss_bytes);
            rss = rss.saturating_add(sample.rss_bytes);
            if let Some(a) = sample.anon_bytes {
                anon = anon.saturating_add(a);
                any_anon = true;
            }
            if let Some(f) = sample.file_bytes {
                file = file.saturating_add(f);
                any_file = true;
            }
        }
        if processes > 0 {
            total_pss = total_pss.saturating_add(pss);
            total_rss = total_rss.saturating_add(rss);
            total_procs += processes;
            buckets.push(MemoryBucket {
                kind: kind.as_str(),
                processes,
                pss_bytes: pss,
                rss_bytes: rss,
                anon_bytes: any_anon.then_some(anon),
                file_bytes: any_file.then_some(file),
            });
        }
    }

    AppMemoryBreakdown {
        has_pss,
        embedded_daemon,
        total_pss_bytes: total_pss,
        total_rss_bytes: total_rss,
        processes: total_procs,
        buckets,
    }
}

#[tauri::command]
pub async fn app_memory_breakdown() -> Result<AppMemoryBreakdown, String> {
    let embedded = crate::daemon::embedded();
    tauri::async_runtime::spawn_blocking(move || collect(embedded))
        .await
        .map_err(|e| format!("não deu para ler a memória do app: {e}"))
}

#[cfg(target_os = "linux")]
fn collect(embedded_daemon: bool) -> AppMemoryBreakdown {
    linux::collect(embedded_daemon)
}

/// Os processos da árvore com o executável do app: os outros são plugins, agents e serviços do daemon embutido. O daemon que o app abriu
/// solto (`daemon`) tem o mesmo executável e fica de fora.
#[cfg(any(windows, test))]
fn own_processes(root: u32, daemon: Option<u32>, family: impl IntoIterator<Item = u32>, exe: impl Fn(u32) -> Option<std::path::PathBuf>) -> Vec<u32> {
    let own = exe(root);
    family.into_iter().filter(|pid| Some(*pid) != daemon && (*pid == root || own.is_none() || exe(*pid) == own)).collect()
}

#[cfg(windows)]
fn collect(embedded_daemon: bool) -> AppMemoryBreakdown {
    use av_core::process::{process_exe, process_family, process_usage};
    let root = std::process::id();
    let mut samples = Vec::new();
    for pid in own_processes(root, crate::daemon::spawned(), process_family(&[root]).into_iter().map(|(pid, _)| pid), process_exe) {
        let Some((rss_bytes, _)) = process_usage(pid) else { continue };
        let kind = if pid == root { BucketKind::Main } else { BucketKind::Helper };
        samples.push(Sample {
            kind: Some(kind),
            rss_bytes,
            pss_bytes: rss_bytes,
            anon_bytes: None,
            file_bytes: None,
        });
    }
    aggregate(&samples, false, embedded_daemon)
}

/// Um processo do app, com leituras que não pesam nele (`crate::logs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub kind: BucketKind,
    pub rss_bytes: u64,
    /// CPU acumulada (usuário + sistema), em microssegundos.
    pub cpu_micros: u64,
}

#[cfg(target_os = "linux")]
pub use linux::{alive, processes};

#[cfg(windows)]
pub fn processes() -> Vec<Process> {
    use av_core::process::{process_exe, process_family, process_usage};
    let root = std::process::id();
    let own = own_processes(root, crate::daemon::spawned(), process_family(&[root]).into_iter().map(|(pid, _)| pid), process_exe);
    let read = |pid| {
        let (rss_bytes, cpu_micros) = process_usage(pid)?;
        // Sem a linha de comando dos outros processos, não dá para saber o papel deles.
        Some(Process { pid, kind: if pid == root { BucketKind::Main } else { BucketKind::Helper }, rss_bytes, cpu_micros })
    };
    own.into_iter().filter_map(read).collect()
}

#[cfg(windows)]
pub fn alive(pid: u32) -> bool {
    av_core::process::process_usage(pid).is_some()
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn processes() -> Vec<Process> {
    Vec::new()
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn alive(_: u32) -> bool {
    true
}

#[cfg(not(any(target_os = "linux", windows)))]
fn collect(embedded_daemon: bool) -> AppMemoryBreakdown {
    aggregate(&[], false, embedded_daemon)
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::{HashMap, HashSet};
    use std::fs;
    use std::path::PathBuf;

    use super::{AppMemoryBreakdown, BucketKind, Process, Sample, aggregate};

    /// O kernel conta a CPU de `/proc` em centésimos de segundo em toda arquitetura que o app atende (`USER_HZ`).
    const MICROS_PER_TICK: u64 = 10_000;

    /// Os processos do app, sem o `smaps_rollup`: ele percorre a memória inteira do processo.
    pub fn processes() -> Vec<Process> {
        let root = std::process::id();
        let self_exe = fs::read_link("/proc/self/exe").ok();
        let read = |pid: u32| {
            let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
            let stat = String::from_utf8_lossy(&fs::read(format!("/proc/{pid}/stat")).ok()?).into_owned();
            Some(Process { pid, kind: kind_of(pid, root), rss_bytes: parse_rss(&status)?, cpu_micros: parse_cpu(&stat)? })
        };
        app_tree_pids(root, self_exe.as_ref()).into_iter().filter_map(read).collect()
    }

    /// Um processo que terminou e ninguém recolheu (zumbi) não conta.
    pub fn alive(pid: u32) -> bool {
        fs::read(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
            let stat = String::from_utf8_lossy(&stat);
            stat.rsplit_once(')').is_some_and(|(_, rest)| !matches!(rest.split_whitespace().next(), Some("Z" | "X") | None))
        })
    }

    pub(super) fn parse_rss(status: &str) -> Option<u64> {
        let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"))?;
        Some(line.split_whitespace().next()?.parse::<u64>().ok()?.saturating_mul(1024))
    }

    /// `utime` e `stime`, os campos 14 e 15 do `stat`.
    pub(super) fn parse_cpu(stat: &str) -> Option<u64> {
        let mut fields = stat.rsplit_once(')')?.1.split_whitespace().skip(11);
        let mut next = || fields.next()?.parse::<u64>().ok();
        Some((next()? + next()?).saturating_mul(MICROS_PER_TICK))
    }

    fn kind_of(pid: u32, root: u32) -> BucketKind {
        if pid == root {
            return BucketKind::Main;
        }
        let cmdline = fs::read(format!("/proc/{pid}/cmdline"))
            .map(|b| String::from_utf8_lossy(&b).replace('\0', " "))
            .unwrap_or_default();
        classify(&cmdline, &read_thread_names(pid))
    }

    pub fn collect(embedded_daemon: bool) -> AppMemoryBreakdown {
        let root = std::process::id();
        let self_exe = fs::read_link("/proc/self/exe").ok();
        let pids = app_tree_pids(root, self_exe.as_ref());
        let mut samples = Vec::with_capacity(pids.len());
        for pid in pids {
            let Some(rollup) = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok() else {
                continue;
            };
            let Some(mut sample) = parse_smaps_rollup(&rollup) else {
                continue;
            };
            sample.kind = Some(kind_of(pid, root));
            samples.push(sample);
        }
        aggregate(&samples, true, embedded_daemon)
    }

    fn app_tree_pids(root: u32, self_exe: Option<&PathBuf>) -> Vec<u32> {
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        let Ok(entries) = fs::read_dir("/proc") else {
            return vec![root];
        };
        for entry in entries.flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else {
                continue;
            };
            if let Some(ppid) = parse_ppid(&stat) {
                children.entry(ppid).or_default().push(pid);
            }
        }
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        // O daemon solto que o app abriu tem o mesmo executável, mas não é do app.
        let daemon = crate::daemon::spawned();
        let mut stack = vec![root];
        while let Some(pid) = stack.pop() {
            if !seen.insert(pid) {
                continue;
            }
            // Filtra para o mesmo binário do app: deixa de fora plugins (`bwrap`), agents e serviços do daemon.
            if pid == root || (Some(pid) != daemon && same_exe(pid, self_exe)) {
                found.push(pid);
                if let Some(kids) = children.get(&pid) {
                    stack.extend(kids.iter().copied());
                }
            }
        }
        found
    }

    fn same_exe(pid: u32, self_exe: Option<&PathBuf>) -> bool {
        let Some(expected) = self_exe else { return true };
        fs::read_link(format!("/proc/{pid}/exe")).ok().as_ref() == Some(expected)
    }

    fn read_thread_names(pid: u32) -> Vec<String> {
        let Ok(entries) = fs::read_dir(format!("/proc/{pid}/task")) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|e| fs::read_to_string(e.path().join("comm")).ok())
            .map(|s| s.trim().to_string())
            .collect()
    }

    pub(super) fn parse_ppid(stat: &str) -> Option<u32> {
        // `/proc/<pid>/stat`: `<pid> (<comm com possíveis espaços e parênteses>) <state> <ppid> ...`
        let after_comm = stat.rsplit_once(')')?.1;
        after_comm.split_whitespace().nth(1)?.parse().ok()
    }

    pub(super) fn classify(cmdline: &str, threads: &[String]) -> BucketKind {
        if cmdline.contains("--type=gpu-process")
            || threads.iter().any(|t| matches!(t.as_str(), "CrGpuMain" | "VizCompositorTh" | "GpuWatchdog"))
        {
            return BucketKind::Gpu;
        }
        // No app, o renderer sai do zygote e segue com `--type=zygote` na linha de comando: quem o denuncia é a thread
        // `Compositor`, que só ele tem (a da GPU é a `VizCompositorTh`, e a do processo principal, `CompositorTileW`).
        if cmdline.contains("--type=renderer")
            || threads.iter().any(|t| matches!(t.as_str(), "Compositor" | "CrRendererMain" | "V8 DefaultWorke"))
        {
            return BucketKind::Renderer;
        }
        BucketKind::Helper
    }

    pub(super) fn parse_smaps_rollup(text: &str) -> Option<Sample> {
        let mut rss = None;
        let mut pss = None;
        let mut anon = None;
        let mut file = None;
        for line in text.lines() {
            let mut parts = line.split_whitespace();
            let Some(key) = parts.next() else { continue };
            let Some(kb) = parts.next().and_then(|v| v.parse::<u64>().ok()) else { continue };
            let bytes = kb.saturating_mul(1024);
            match key {
                "Rss:" => rss = Some(bytes),
                "Pss:" => pss = Some(bytes),
                "Pss_Anon:" => anon = Some(bytes),
                "Pss_File:" => file = Some(bytes),
                _ => {}
            }
        }
        let rss_bytes = rss?;
        Some(Sample {
            kind: None,
            rss_bytes,
            pss_bytes: pss.unwrap_or(rss_bytes),
            anon_bytes: anon,
            file_bytes: file,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrega_por_papel_e_soma_totais() {
        let samples = [
            Sample { kind: Some(BucketKind::Main), rss_bytes: 500, pss_bytes: 300, anon_bytes: Some(150), file_bytes: Some(140) },
            Sample { kind: Some(BucketKind::Renderer), rss_bytes: 400, pss_bytes: 350, anon_bytes: Some(250), file_bytes: Some(60) },
            Sample { kind: Some(BucketKind::Helper), rss_bytes: 100, pss_bytes: 20, anon_bytes: Some(10), file_bytes: Some(10) },
            Sample { kind: Some(BucketKind::Helper), rss_bytes: 80, pss_bytes: 15, anon_bytes: Some(8), file_bytes: Some(7) },
        ];
        let report = aggregate(&samples, true, true);
        assert_eq!(report.total_pss_bytes, 685);
        assert_eq!(report.total_rss_bytes, 1080);
        assert_eq!(report.processes, 4);
        assert_eq!(report.buckets.len(), 3);
        assert_eq!(report.buckets[0].kind, "main");
        assert_eq!(report.buckets[1].kind, "renderer");
        assert_eq!(report.buckets[2].kind, "helper");
        assert_eq!(report.buckets[2].processes, 2);
        assert_eq!(report.buckets[2].pss_bytes, 35);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn le_a_memoria_e_a_cpu_sem_pesar_no_processo() {
        assert_eq!(linux::parse_rss("Name:\tapp\nVmRSS:\t  2048 kB\nRssAnon:\t 1 kB\n"), Some(2048 * 1024));
        assert_eq!(linux::parse_rss("Name:\tkthreadd\n"), None);
        // O nome do processo pode ter espaços e parênteses.
        let stat = "42 (app (gpu) x) S 1 42 42 0 -1 4194304 100 0 0 0 250 50 0 0 20 0 1 0 123 0 0";
        assert_eq!(linux::parse_cpu(stat), Some(3_000_000));
        let own = processes().into_iter().find(|p| p.pid == std::process::id()).unwrap();
        assert!(own.kind == BucketKind::Main && own.rss_bytes > 0);
        assert!(alive(std::process::id()));
        let mut child = std::process::Command::new("true").spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!alive(child.id()), "terminou, mesmo sem ninguém recolher");
        child.wait().unwrap();
    }

    #[test]
    fn agents_e_servicos_do_daemon_embutido_nao_sao_memoria_do_app() {
        let exe = |pid| match pid {
            1 | 2 => Some("app.exe".into()),
            3 => Some("node.exe".into()),
            _ => None,
        };
        assert_eq!(own_processes(1, None, [1, 2, 3, 4], exe), [1, 2]);
        assert_eq!(own_processes(1, Some(2), [1, 2, 3, 4], exe), [1], "o daemon que o app abriu tem o mesmo executável, e não é do app");
        assert_eq!(own_processes(1, None, [1, 2], |_| None), [1, 2], "sem saber o do app, nada é tirado");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn le_smaps_rollup_e_classifica_subprocessos_cef() {
        let sample = linux::parse_smaps_rollup(
            "00400000-7fff0000 ---p 00000000 00:00 0 [rollup]\n\
             Rss:              531456 kB\n\
             Pss:              343040 kB\n\
             Pss_Anon:         174080 kB\n\
             Pss_File:         166912 kB\n",
        )
        .unwrap();
        assert_eq!(sample.rss_bytes, 531_456 * 1024);
        assert_eq!(sample.pss_bytes, 343_040 * 1024);
        assert_eq!(sample.anon_bytes, Some(174_080 * 1024));
        assert_eq!(sample.file_bytes, Some(166_912 * 1024));

        assert_eq!(linux::parse_ppid("1234 (agent-vision (app)) S 42 1 1"), Some(42));
        assert_eq!(linux::classify("--type=zygote", &["VizCompositorTh".into()]), BucketKind::Gpu);
        assert_eq!(linux::classify("--type=zygote", &["CrRendererMain".into()]), BucketKind::Renderer);
        // As threads do renderer no app em execução, que não tem nenhuma das duas de cima.
        let threads = |names: &str| names.split(' ').map(String::from).collect::<Vec<_>>();
        let renderer = threads("agent-vision-ap Chrome_ChildIOT Compositor HangWatcher MemoryInfra PerfettoTrace ThreadPoolForeg");
        assert_eq!(linux::classify("--type=zygote", &renderer), BucketKind::Renderer);
        assert_eq!(linux::classify("--type=zygote", &threads("agent-vision-ap Chrome_ChildIOT VizCompositorTh")), BucketKind::Gpu);
        assert_eq!(linux::classify("--type=zygote", &["NetworkService".into()]), BucketKind::Helper);
        assert_eq!(linux::classify("--type=zygote", &["agent-vision-ap".into()]), BucketKind::Helper);
    }
}
