//! Os commits que o central manda e busca nesta máquina, para os passos de workflow (ADR 0130). O que entra e sai do repositório é de
//! [`crate::git::pack`]; quem recebe o pedido é o daemon (`machines/serve.rs`).
//!
//! # Regras
//!
//! - **Cada pedaço confere tudo de novo**: o central, o projeto ou a dona da tarefa, e a permissão `code`. Negado, o que já tinha chegado é apagado.
//!   Logo antes de gravar no projeto confere-se outra vez.
//! - **Só o central pede**, e a máquina só empacota o trabalho de uma tarefa que ele pediu, parada e com worktree.
//! - **Repetir não faz de novo.** Um pedaço fora do ponto não é gravado: a resposta diz quantos bytes já chegaram (`received`), e o central continua dali.
//!   Um pedaço vazio só pergunta onde parou. O último pedaço repetido responde `done`.
//! - **Sem pacote** (`size` zero), o commit já está aqui: ele é conferido, e a referência dele, renovada.
//! - **Nada cresce sem teto**: o tamanho anunciado é conferido antes de gravar, cada central tem [`MAX_OPEN`] transferências (uma nova toma o lugar da
//!   que está parada há mais tempo), e a esquecida sai depois de [`KEEP`].
//! - **Os temporários somem** quando a transferência acaba, falha ou vence, e na subida ([`Manager::clear_code`]). Uma transferência não sobrevive ao
//!   daemon: o central recomeça.
//! - Um pacote que não está mais aqui é `busy`, e não `not_found`: o central pede outro. Ele avisa que recebeu o pacote inteiro pedindo o que vem depois do
//!   último byte.
//! - **Nenhuma mensagem leva caminho da máquina.**

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use uuid::Uuid;

use super::remote_inbox::{Answer, invalid, refuse};
use super::{Manager, ManagerError};
use crate::git::pack::{self, Expected, Pack, Partial};
use crate::git::{GitError, is_full_sha};
use crate::model::{Task, WorktreeState};
use crate::remote::{
    CODE_CHUNK, CODE_SLICE, CodeChunk, CodeGetParams, CodeHave, CodeHaveParams, CodePack, CodePackParams, CodePut, CodePutParams, DEFAULT_CODE_MB, MAX_HAVE,
    RemotePermission, code,
};

/// Transferências abertas de um central.
const MAX_OPEN: usize = 4;
/// Quanto uma delas espera o próximo pedaço.
const KEEP: Duration = Duration::from_secs(60 * 60);

pub(super) struct Transfers(Mutex<State>);

struct State {
    dir: PathBuf,
    /// Em bytes.
    limit: u64,
    /// Por central e transferência.
    open: HashMap<(Uuid, Uuid), Open>,
    /// As tarefas que estão sendo empacotadas.
    packing: HashSet<Uuid>,
    /// O que acontece enquanto um pacote é conferido.
    #[cfg(test)]
    meanwhile: Option<Box<dyn FnOnce() + Send>>,
}

struct Open {
    used: Instant,
    /// A tarefa de um pacote que sai.
    task: Option<Uuid>,
    transfer: Arc<Mutex<Transfer>>,
}

/// O anúncio de um pacote, igual em todos os pedaços.
#[derive(Clone, PartialEq)]
struct Head {
    project: Uuid,
    tip: String,
    size: u64,
    sha256: String,
}

enum Transfer {
    Arriving { head: Head, partial: Partial },
    Arrived(Head),
    Leaving(Pack),
    /// Falhou: quem ainda a tinha na mão recomeça.
    Dropped,
}

impl Default for Transfers {
    fn default() -> Self {
        let dir = std::env::temp_dir().join(format!("agent-vision-code-{}", Uuid::new_v4()));
        Self(Mutex::new(State { dir, limit: bytes_of(DEFAULT_CODE_MB), open: HashMap::new(), packing: HashSet::new(), #[cfg(test)] meanwhile: None }))
    }
}

/// O limite em bytes; zero é sem limite.
fn bytes_of(mb: u64) -> u64 {
    if mb == 0 { u64::MAX } else { mb.saturating_mul(1024 * 1024) }
}

impl State {
    fn sweep(&mut self, now: Instant) {
        self.open.retain(|_, open| now.duration_since(open.used) < KEEP);
    }

    /// Abre lugar para mais uma transferência de `central`.
    fn admit(&mut self, key: (Uuid, Uuid), task: Option<Uuid>, transfer: Transfer) -> Arc<Mutex<Transfer>> {
        self.sweep(Instant::now());
        // O pacote novo de uma tarefa vale no lugar do anterior.
        self.open.retain(|(central, _), open| task.is_none() || *central != key.0 || open.task != task);
        while self.open.keys().filter(|(central, _)| *central == key.0).count() >= MAX_OPEN {
            let oldest = self.open.iter().filter(|((central, _), _)| *central == key.0).min_by_key(|(_, open)| open.used).map(|(key, _)| *key);
            let Some(oldest) = oldest else { break };
            self.open.remove(&oldest);
        }
        let transfer = Arc::new(Mutex::new(transfer));
        self.open.insert(key, Open { used: Instant::now(), task, transfer: transfer.clone() });
        transfer
    }

    fn touch(&mut self, key: (Uuid, Uuid)) -> Option<&Open> {
        let open = self.open.get_mut(&key)?;
        open.used = Instant::now();
        Some(open)
    }
}

/// Uma tarefa sendo empacotada; sai da lista quando acaba, também num pânico.
struct Packing<'a>(&'a Transfers, Uuid);

impl Drop for Packing<'_> {
    fn drop(&mut self) {
        self.0.state().packing.remove(&self.1);
    }
}

impl Transfers {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Transfers {
    fn meanwhile(&self) {
        #[cfg(test)]
        if let Some(happens) = { self.state().meanwhile.take() } {
            happens();
        }
    }
}

fn held(transfer: &Mutex<Transfer>) -> MutexGuard<'_, Transfer> {
    transfer.lock().unwrap_or_else(|p| p.into_inner())
}

fn git(e: GitError) -> super::Refusal {
    ManagerError::from(e).into()
}

fn disk(e: std::io::Error) -> super::Refusal {
    ManagerError::Internal(e.into()).into()
}

fn check_commits(commits: &[String]) -> Answer<()> {
    if commits.len() > MAX_HAVE || !commits.iter().all(|sha| is_full_sha(sha)) {
        return Err(invalid(format!("a lista de commits precisa ter até {MAX_HAVE}, todos com o SHA inteiro")));
    }
    Ok(())
}

impl Manager {
    /// Onde ficam os pacotes em trânsito e o maior que esta máquina aceita ou manda (`AV_REMOTE_CODE_MB`; 0 é sem limite).
    pub fn set_code_transfers(&self, dir: PathBuf, limit_mb: u64) {
        let mut state = self.inner.code.state();
        (state.dir, state.limit) = (dir, bytes_of(limit_mb));
    }

    /// A pasta e o limite, em bytes, de [`Manager::set_code_transfers`].
    pub fn code_transfers(&self) -> (PathBuf, u64) {
        let state = self.inner.code.state();
        (state.dir.clone(), state.limit)
    }

    /// Apaga o que uma queda deixou. Na subida, antes de qualquer troca.
    pub fn clear_code(&self) {
        pack::clear(&self.code_transfers().0);
    }

    /// Larga as transferências esquecidas.
    pub fn sweep_code(&self) {
        self.inner.code.state().sweep(Instant::now());
    }

    /// A pasta do projeto, se `central` pode trocar commits com ele agora.
    fn inbox_code_project(&self, central: Uuid, project: Uuid) -> Answer<PathBuf> {
        let grant = self.inbox_grant(central, project)?;
        super::remote_inbox::permitted(&grant, RemotePermission::Code)?;
        let project = self.project(project).map_err(|_| refuse(code::DENIED, "o projeto não está mais cadastrado na máquina"))?;
        Ok(PathBuf::from(project.path))
    }

    /// A tarefa, se `central` pode trazer os commits dela agora. Se não, o pacote dela que estava aberto some.
    fn inbox_code_task(&self, central: Uuid, task: Uuid) -> Answer<Task> {
        let admitted = self.code_task(central, task);
        if admitted.is_err() {
            self.inner.code.state().open.retain(|(of, _), open| *of != central || open.task != Some(task));
        }
        admitted
    }

    fn code_task(&self, central: Uuid, task: Uuid) -> Answer<Task> {
        let admitted = self.inbox_admit(central, task, Some(RemotePermission::Code))?;
        if admitted.row.deleted {
            return Err(refuse(code::GONE, "a tarefa foi apagada na máquina"));
        }
        Ok(self.get_task(task)?)
    }

    fn drop_transfer(&self, central: Uuid, transfer: Uuid) {
        self.inner.code.state().open.remove(&(central, transfer));
    }

    /// Dos commits do central, os que o projeto tem.
    pub fn inbox_code_have(&self, central: Uuid, params: &CodeHaveParams) -> Answer<CodeHave> {
        let project = self.inbox_code_project(central, params.project_id)?;
        check_commits(&params.commits)?;
        Ok(CodeHave { known: pack::known(&project, &params.commits).map_err(git)? })
    }

    /// Um pedaço do pacote que leva um commit ao projeto.
    pub fn inbox_code_put(&self, central: Uuid, params: &CodePutParams) -> Answer<CodePut> {
        let done = self.code_put(central, params);
        // Recusado, nada do que chegou serve mais. O conflito é de outro pacote, e não deste.
        if done.as_ref().is_err_and(|refusal| refusal.code != code::CONFLICT) {
            self.drop_transfer(central, params.transfer);
        }
        done
    }

    fn code_put(&self, central: Uuid, params: &CodePutParams) -> Answer<CodePut> {
        self.inbox_code_project(central, params.project_id)?;
        check_commits(std::slice::from_ref(&params.tip))?;
        let (dir, limit) = self.code_transfers();
        if params.size > limit {
            let (size, limit) = (params.size.div_ceil(1024 * 1024), limit / (1024 * 1024));
            return Err(invalid(format!("o pacote tem {size} MB e passa do limite de {limit} MB da máquina (AV_REMOTE_CODE_MB nela)")));
        }
        // O tamanho antes de decodificar; o base64 ocupa quatro bytes a cada três.
        let data = Some(&params.data).filter(|data| data.len() <= CODE_CHUNK.div_ceil(3) * 4).and_then(|data| STANDARD.decode(data).ok());
        let data = data.filter(|data| data.len() <= CODE_CHUNK && params.offset.checked_add(data.len() as u64).is_some_and(|end| end <= params.size));
        let data = data.ok_or_else(|| invalid("o pedaço do pacote não serve: é grande demais ou passa do tamanho anunciado"))?;

        let head = Head { project: params.project_id, tip: params.tip.to_ascii_lowercase(), size: params.size, sha256: params.sha256.clone() };
        let key = (central, params.transfer);
        let known = self.inner.code.state().touch(key).map(|open| open.transfer.clone());
        let transfer = match known {
            Some(transfer) => transfer,
            // Uma transferência que não está aqui começa do começo.
            None if params.offset > 0 => return Ok(CodePut { received: 0, done: false }),
            None => {
                let partial = Partial::new_in(&dir).map_err(disk)?;
                self.inner.code.state().admit(key, None, Transfer::Arriving { head: head.clone(), partial })
            }
        };
        let mut transfer = held(&transfer);
        match &mut *transfer {
            Transfer::Arriving { head: known, .. } | Transfer::Arrived(known) if *known != head => {
                return Err(refuse(code::CONFLICT, "esta transferência já foi usada com outro pacote"));
            }
            Transfer::Leaving(_) => return Err(refuse(code::CONFLICT, "esta transferência já foi usada com outro pacote")),
            Transfer::Dropped => return Ok(CodePut { received: 0, done: false }),
            Transfer::Arrived(_) => return Ok(CodePut { received: params.size, done: true }),
            Transfer::Arriving { partial, .. } => {
                if params.offset != partial.received() {
                    return Ok(CodePut { received: partial.received(), done: false });
                }
                if let Err(e) = partial.append(&data) {
                    *transfer = Transfer::Dropped;
                    return Err(disk(e));
                }
                if partial.received() < params.size {
                    return Ok(CodePut { received: partial.received(), done: false });
                }
            }
        }
        // Inteiro: daqui ele entra, ou some.
        let Transfer::Arriving { partial, .. } = std::mem::replace(&mut *transfer, Transfer::Dropped) else { unreachable!("conferido acima") };
        self.code_store(central, &head, (head.size > 0).then_some(&partial))?;
        *transfer = Transfer::Arrived(head);
        Ok(CodePut { received: params.size, done: true })
    }

    fn code_store(&self, central: Uuid, head: &Head, partial: Option<&Partial>) -> Answer<()> {
        let project = self.inbox_code_project(central, head.project)?;
        let expected = Expected { tip: &head.tip, size: head.size, sha256: &head.sha256, base: None, limit: self.code_transfers().1 };
        let checked = pack::check(&project, partial, expected).map_err(git)?;
        self.inner.code.meanwhile();
        // Conferir um pacote grande demora: a permissão pode ter saído.
        self.inbox_code_project(central, head.project)?;
        checked.store().map_err(git)?;
        tracing::info!(project = %head.project, bytes = head.size, "máquinas: o central mandou commits");
        Ok(())
    }

    /// Empacota o trabalho de uma tarefa parada, com o que está solto na worktree num commit.
    pub fn inbox_code_pack(&self, central: Uuid, params: &CodePackParams) -> Answer<CodePack> {
        let task = self.inbox_code_task(central, params.task_id)?;
        check_commits(&params.have)?;
        if !self.inner.code.state().packing.insert(task.id) {
            return Err(refuse(code::BUSY, "a máquina já está empacotando o trabalho desta tarefa"));
        }
        let _packing = Packing(&self.inner.code, task.id);
        let tip = self.code_tip(&task)?;
        let transfer = Uuid::new_v4();
        if params.have.iter().any(|sha| sha.eq_ignore_ascii_case(&tip)) {
            return Ok(CodePack { transfer, tip, size: 0, sha256: String::new() });
        }
        let worktree = self.worktree_of(&task)?;
        let (dir, limit) = self.code_transfers();
        let pack = pack::build(Path::new(&worktree.repo), &dir, &tip, &params.have, limit).map_err(git)?;
        let answer = CodePack { transfer, tip, size: pack.size, sha256: pack.sha256.clone() };
        self.inner.code.state().admit((central, transfer), Some(task.id), Transfer::Leaving(pack));
        Ok(answer)
    }

    /// O último commit da tarefa. Enquanto ele é feito, nenhum turno abre nela.
    fn code_tip(&self, task: &Task) -> Answer<String> {
        let wt = self.worktree_of(task)?;
        if wt.state != WorktreeState::Active {
            return pack::deliver(&wt, "").map_err(git);
        }
        // Ainda vai parar: o central tenta de novo.
        if !task.status.is_settled() || self.engaged(task.id) {
            return Err(refuse(code::BUSY, "a tarefa ainda está trabalhando na máquina"));
        }
        let (task, wt, _held) = self.hold_worktree(task.id)?;
        let title = task.title.as_deref().unwrap_or(&task.spec.prompt);
        let message: String = title.lines().next().unwrap_or_default().trim().chars().take(72).collect();
        pack::deliver(&wt, &message).map_err(git)
    }

    /// Um pedaço do pacote de uma tarefa.
    pub fn inbox_code_get(&self, central: Uuid, params: &CodeGetParams) -> Answer<CodeChunk> {
        self.inbox_code_task(central, params.task_id)?;
        let key = (central, params.transfer);
        let found = self.inner.code.state().touch(key).filter(|open| open.task == Some(params.task_id)).map(|open| open.transfer.clone());
        let gone = || refuse(code::BUSY, "o pacote não está mais aberto na máquina; peça outro");
        let found = found.ok_or_else(gone)?;
        let found = held(&found);
        let Transfer::Leaving(pack) = &*found else { return Err(gone()) };
        if params.offset > pack.size {
            return Err(invalid("o pacote acaba antes do pedaço pedido"));
        }
        if params.offset == pack.size {
            // O central já o tem inteiro.
            self.drop_transfer(central, params.transfer);
            return Ok(CodeChunk { data: String::new() });
        }
        Ok(CodeChunk { data: STANDARD.encode(pack.slice(params.offset, CODE_SLICE).map_err(disk)?) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transferencia_parada_da_lugar_a_nova_e_a_esquecida_vence() {
        let transfers = Transfers::default();
        let mut state = transfers.state();
        let (central, other) = (Uuid::new_v4(), Uuid::new_v4());
        let ids: Vec<Uuid> = (0..=MAX_OPEN).map(|_| Uuid::new_v4()).collect();
        state.admit((other, ids[0]), None, Transfer::Dropped);
        for id in &ids[..MAX_OPEN] {
            state.admit((central, *id), None, Transfer::Dropped);
        }
        // A primeira voltou a andar: quem sai é a segunda.
        let now = Instant::now() + Duration::from_secs(1);
        state.open.get_mut(&(central, ids[0])).unwrap().used = now;
        state.admit((central, ids[MAX_OPEN]), None, Transfer::Dropped);
        let open = |state: &State, id: Uuid| state.open.contains_key(&(central, id));
        assert!(open(&state, ids[0]) && !open(&state, ids[1]) && open(&state, ids[MAX_OPEN]) && state.open.contains_key(&(other, ids[0])));

        // O pacote novo de uma tarefa toma o lugar do anterior.
        let task = Some(Uuid::new_v4());
        state.open.clear();
        state.admit((central, ids[0]), task, Transfer::Dropped);
        state.admit((central, ids[1]), task, Transfer::Dropped);
        assert!(!open(&state, ids[0]) && open(&state, ids[1]));

        state.sweep(Instant::now() + KEEP / 2);
        assert_eq!(state.open.len(), 1);
        state.sweep(Instant::now() + KEEP);
        assert!(state.open.is_empty());
    }

    /// A permissão que sai enquanto o pacote é conferido ainda o segura.
    #[test]
    fn a_permissao_que_sai_no_meio_segura_o_pacote() {
        use crate::machines::{Central, SecretPlace};
        let dir = tempfile::tempdir().unwrap();
        let commit = |folder: &str, text: &str| {
            let repo = git2::Repository::init(dir.path().join(folder)).unwrap();
            let mut tree = repo.treebuilder(None).unwrap();
            tree.insert("a.txt", repo.blob(text.as_bytes()).unwrap(), 0o100644).unwrap();
            let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
            let id = tree.write().unwrap();
            repo.commit(Some("HEAD"), &who, &who, text, &repo.find_tree(id).unwrap(), &[]).unwrap().to_string()
        };
        commit("projeto", "um");
        let tip = commit("central", "dois");
        let mgr = Manager::new(crate::Store::in_memory().unwrap()).unwrap();
        mgr.set_code_transfers(dir.path().join("transito"), 200);
        let central = Central {
            addr: "a:1".into(), fingerprint: "ab".into(), id: Uuid::new_v4(), name: "casa".into(), joined_at: chrono::Utc::now(), token: SecretPlace::File, stopped: None,
        };
        mgr.set_machine_central(Some(&central)).unwrap();
        let project = mgr.add_project(dir.path().join("projeto").to_str().unwrap(), None).unwrap().id;
        let share = || {
            let grant = crate::remote::ProjectGrant { project_id: project, permissions: vec![RemotePermission::Code], full: false };
            mgr.set_machine_grant(grant).unwrap().unwrap();
        };
        share();
        let pack = pack::build(&dir.path().join("central"), dir.path(), &tip, &[], u64::MAX).unwrap();
        let put = || {
            let data = STANDARD.encode(pack.slice(0, CODE_CHUNK).unwrap());
            let (size, sha256) = (pack.size, pack.sha256.clone());
            mgr.inbox_code_put(central.owner(), &CodePutParams { project_id: project, transfer: Uuid::new_v4(), tip: tip.clone(), size, sha256, offset: 0, data })
        };
        let other = mgr.clone();
        mgr.inner.code.state().meanwhile = Some(Box::new(move || assert!(other.remove_machine_grant(project).unwrap())));
        assert_eq!(put().unwrap_err().code, code::DENIED);
        let arrived = || git2::Repository::open(dir.path().join("projeto")).unwrap().find_commit(git2::Oid::from_str(&tip).unwrap()).is_ok();
        assert!(!arrived());
        share();
        assert!(put().unwrap().done && arrived());
    }
}
