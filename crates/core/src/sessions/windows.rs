//! Acompanha /clear no terminal sem escolher sessões por proximidade de horário.
//! A data só restringe os candidatos. O Restart Manager confirma o processo
//! que mantém o arquivo aberto. Não solicitamos parada ou reinício.

use super::{Agent, Homes, newest_files};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::System::RestartManager::*;

struct Query(u32);
impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: só existe após RmStartSession bem-sucedido.
        unsafe { RmEndSession(self.0) };
    }
}

fn held_by(file: &Path, family: &[(u32, u32)]) -> bool {
    let wide: Vec<_> = file.as_os_str().encode_wide().chain([0]).collect();
    let mut handle = 0;
    let mut key = [0u16; 33];
    // SAFETY: chave de 32 caracteres e NUL, caminho terminado em NUL e
    // buffers de saída vivos durante as chamadas. Qualquer falha recusa a troca.
    unsafe {
        if RmStartSession(&mut handle, 0, key.as_mut_ptr()) != 0 {
            return false;
        }
        let session = Query(handle);
        if RmRegisterResources(
            session.0,
            1,
            &wide.as_ptr(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
        ) != 0
        {
            return false;
        }
        let mut entries: [RM_PROCESS_INFO; 16] = std::mem::zeroed();
        let (mut needed, mut count, mut reasons) = (0, entries.len() as u32, 0);
        RmGetList(
            session.0,
            &mut needed,
            &mut count,
            entries.as_mut_ptr(),
            &mut reasons,
        ) == 0
            && entries[..count as usize]
                .iter()
                .any(|e| family.iter().any(|&(pid, _)| pid == e.Process.dwProcessId))
    }
}

pub(crate) fn changed_session(
    homes: &Homes,
    agent: Agent,
    pid: u32,
    current: &Path,
    since: i64,
) -> Option<String> {
    let candidates = match agent {
        Agent::Codex => newest_files(&homes.codex.join("sessions"), 3, 32),
        Agent::Omp => newest_files(current.parent()?, 0, 32),
        _ => return None,
    };
    let mut candidates = candidates
        .into_iter()
        .filter(|(file, at)| file != current && *at as i64 >= since)
        .peekable();
    candidates.peek()?;
    let family = crate::process::process_family(&[pid]);
    let mut found = None;
    for (path, _) in candidates.take(4) {
        let Some(stem) = path.file_stem().and_then(|n| n.to_str()) else {
            continue;
        };
        let id = match agent {
            Agent::Codex => stem
                .strip_prefix("rollout-")
                .and_then(|s| s.get(s.len().checked_sub(36)?..)),
            _ => stem.rsplit_once('_').map(|(_, id)| id),
        };
        if let Some(id) = id
            && held_by(&path, &family)
        {
            if found.is_some() {
                return None;
            }
            found = Some(id.to_owned());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segue_codex_e_omp_somente_com_arquivo_aberto() {
        let temp = tempfile::tempdir().unwrap();
        let homes = Homes {
            claude: vec![],
            codex: temp.path().join("codex"),
            omp: temp.path().join("omp"),
            agy: temp.path().join("agy"),
        };
        let id = "00000000-1234-4321-8765-111111111111";
        let pid = std::process::id();
        for (agent, dir, name) in [
            (
                Agent::Codex,
                homes.codex.join("sessions/2026/12/22"),
                format!("rollout-2026-12-22-{id}.jsonl"),
            ),
            (
                Agent::Omp,
                homes.omp.join("sessions/projeto"),
                format!("2026-12-22_{id}.jsonl"),
            ),
        ] {
            std::fs::create_dir_all(&dir).unwrap();
            let old = dir.join("old.jsonl");
            let file = std::fs::File::create(dir.join(name)).unwrap();
            assert_eq!(
                changed_session(&homes, agent, pid, &old, 0).as_deref(),
                Some(id)
            );
            drop(file);
            assert_eq!(changed_session(&homes, agent, pid, &old, 0), None);
        }
    }

    #[test]
    fn distingue_arquivo_aberto_do_arquivo_alheio() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sessão com espaço.jsonl");
        let file = std::fs::File::create(&path).unwrap();
        let pid = std::process::id();
        assert!(held_by(&path, &[(pid, pid)]));
        assert!(!held_by(&path, &[(0, 0)]));
        drop(file);
        assert!(!held_by(&path, &[(pid, pid)]));
    }
}
