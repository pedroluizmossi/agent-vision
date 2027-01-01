//! Publicar a mudança de uma tarefa numa branch do Azure Repos e abrir o pull request.
//!
//! A API de pushes não recebe uma árvore: recebe mudanças (`add`, `edit` e `delete`) sobre a do commit pai. O protocolo pede outra
//! coisa, a árvore de `start` com os arquivos por cima e `parent` como pai. Quando os dois diferem (a segunda publicação), o que
//! `parent` tem de diferente de `start` e não está nos arquivos volta ao que era: é o que a tarefa desfez.
//!
//! - **O conteúdo vai por referência** e nunca passa por aqui, nem o que volta ao que era.
//! - **A branch só anda de onde se espera.** O push leva o commit em que ela precisa estar, e o serviço recusa se já é outro. Se a
//!   branch não está em `parent` (refazer, ou uma branch atrás), o commit nasce numa branch temporária e a de verdade é
//!   movida de uma vez. A temporária sempre some.
//! - **O bit de execução:** a API não tem campo para ele. O que saiu diferente do pedido é conferido na árvore publicada e dito num
//!   comentário, e não na descrição: ali, a próxima atualização acharia que alguém editou o texto.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use av_plugin_sdk::{Context, Error, HttpRequest, codes};
use serde_json::{Value, json};

use super::pulls::{self, DESCRIPTION, Repo, Thread, sha};
use super::{API, segment, send, values};
use crate::invalid;

const NONE: &str = "0000000000000000000000000000000000000000";
const MAX_TITLE: usize = 400;
/// Pastas lidas numa publicação. O que a tarefa mudou cabe com folga.
const MAX_TREES: usize = 1000;
/// Arquivos que voltam ao que eram.
const MAX_RESTORED: usize = 200;
const MAX_LISTED: usize = 20;

fn conflict(message: impl Into<String>) -> Error {
    Error::with_code(codes::CONFLICT, message)
}

fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    id: String,
    mode: String,
    tree: bool,
}

impl Entry {
    /// Um arquivo comum: não é link simbólico nem submódulo.
    fn is_file(&self) -> bool {
        self.mode.starts_with("100")
    }

    fn executable(&self) -> bool {
        self.mode == "100755"
    }
}

/// As pastas do repositório já lidas, pelo SHA.
struct Trees<'a> {
    ctx: &'a Context,
    repo: &'a Repo,
    read: HashMap<String, Rc<BTreeMap<String, Entry>>>,
}

impl Trees<'_> {
    fn folder(&mut self, id: &str) -> Result<Rc<BTreeMap<String, Entry>>, Error> {
        if let Some(known) = self.read.get(id) {
            return Ok(Rc::clone(known));
        }
        if self.read.len() >= MAX_TREES {
            return Err(invalid("a mudança passa por pastas demais para publicar no Azure DevOps"));
        }
        let found = self.repo.get(self.ctx, &format!("trees/{id}"))?;
        let entries = found["treeEntries"].as_array().ok_or_else(|| Error::new("o Azure DevOps não devolveu os arquivos do commit"))?;
        let entries: BTreeMap<String, Entry> = entries.iter().filter_map(|e| {
            let entry = Entry { id: sha(&e["objectId"], "arquivo").ok()?, mode: e["mode"].as_str()?.to_owned(), tree: e["gitObjectType"] == "tree" };
            Some((e["relativePath"].as_str()?.to_owned(), entry))
        }).collect();
        let entries = Rc::new(entries);
        self.read.insert(id.to_owned(), Rc::clone(&entries));
        Ok(entries)
    }

    /// O arquivo num caminho a partir da raiz. Uma pasta não conta.
    fn file(&mut self, root: &str, path: &str) -> Result<Option<Entry>, Error> {
        let mut folder = root.to_owned();
        let mut parts = path.split('/').peekable();
        while let Some(part) = parts.next() {
            let entry = self.folder(&folder)?.get(part).cloned();
            match (entry, parts.peek()) {
                (Some(entry), None) if !entry.tree => return Ok(Some(entry)),
                (Some(entry), Some(_)) if entry.tree => folder = entry.id,
                _ => return Ok(None),
            }
        }
        Ok(None)
    }

    /// Os arquivos que diferem entre duas árvores. As pastas iguais nem são lidas.
    fn differ(&mut self, a: Option<&str>, b: Option<&str>, prefix: &str, out: &mut BTreeSet<String>) -> Result<(), Error> {
        let a = a.map(|id| self.folder(id)).transpose()?.unwrap_or_default();
        let b = b.map(|id| self.folder(id)).transpose()?.unwrap_or_default();
        for name in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
            let (old, new) = (a.get(name), b.get(name));
            if old == new {
                continue;
            }
            let path = format!("{prefix}{name}");
            if [old, new].into_iter().flatten().any(|entry| !entry.tree) {
                out.insert(path.clone());
            }
            let inside = |entry: Option<&Entry>| entry.filter(|e| e.tree).map(|e| e.id.clone());
            let (old, new) = (inside(old), inside(new));
            if old.is_some() || new.is_some() {
                self.differ(old.as_deref(), new.as_deref(), &format!("{path}/"), out)?;
            }
        }
        Ok(())
    }
}

/// Um conteúdo de `start`, guardado no daemon.
fn stored(ctx: &Context, repo: &Repo, entry: &Entry) -> Result<String, Error> {
    let mut request = HttpRequest::new("GET", format!(
        "{}/{}/_apis/git/repositories/{}/blobs/{}?$format=octetstream&{API}",
        repo.org, segment(&repo.project), segment(&repo.name), entry.id
    )).header("accept", "application/octet-stream");
    request.save = true;
    send(ctx, &repo.org, &request)?.file.ok_or_else(|| Error::new("o Azure DevOps não devolveu o conteúdo de um arquivo"))
}

/// As mudanças sobre a árvore de `parent` que dão a de `start` com os arquivos por cima.
fn changes(ctx: &Context, repo: &Repo, trees: &mut Trees, files: &[Value], start: &str, parent: &str) -> Result<Vec<Value>, Error> {
    let (mut gone, mut kept) = (Vec::new(), Vec::new());
    let mut seen = BTreeSet::new();
    // Quem já existe no pai é editado; quem não existe, acrescentado. O contrário o serviço recusa.
    let mut write = |path: &str, file: &str, now: Option<&Entry>| match now {
        Some(entry) if !entry.is_file() => Err(invalid(format!("{path}: o Azure DevOps não troca um link simbólico ou submódulo por um arquivo"))),
        now => {
            kept.push(json!({
                "changeType": if now.is_some() { "edit" } else { "add" },
                "item": { "path": format!("/{path}") },
                "newContent": { "content": { "$file": file }, "contentType": "base64encoded" },
            }));
            Ok(())
        }
    };
    let delete = |path: &str| json!({ "changeType": "delete", "item": { "path": format!("/{path}") } });
    for file in files {
        let path = file["path"].as_str().unwrap_or_default();
        seen.insert(path.to_owned());
        let now = trees.file(parent, path)?;
        match file["file"].as_str() {
            // Já está assim no pai: um `edit` que não muda nada não é uma mudança.
            Some(_) if now.as_ref().is_some_and(|entry| entry.is_file() && file["blob"] == entry.id.as_str()) => {}
            Some(id) => write(path, id, now.as_ref())?,
            None if now.is_some() => gone.push(delete(path)),
            None => {}
        }
    }
    let mut undone = BTreeSet::new();
    if start != parent {
        trees.differ(Some(start), Some(parent), "", &mut undone)?;
    }
    let undone: Vec<&String> = undone.iter().filter(|path| !seen.contains(*path)).collect();
    if undone.len() > MAX_RESTORED {
        return Err(invalid(format!("mais de {MAX_RESTORED} arquivos do pull request teriam de voltar ao que eram: refaça a branch")));
    }
    for path in undone {
        let now = trees.file(parent, path)?;
        match trees.file(start, path)? {
            Some(old) if !old.is_file() => return Err(invalid(format!("{path}: o Azure DevOps não publica link simbólico nem submódulo"))),
            Some(old) => write(path, &stored(ctx, repo, &old)?, now.as_ref())?,
            None if now.is_some() => gone.push(delete(path)),
            None => {}
        }
    }
    // Antes o que sai: um arquivo pode dar lugar a uma pasta de mesmo nome.
    Ok(gone.into_iter().chain(kept).collect())
}

/// Faz o commit sobre `parent` e deixa a branch nele. A branch está em `parent` ou não existe. Devolve o commit.
fn push(ctx: &Context, repo: &Repo, branch: &str, parent: &str, message: &Value, changes: &[Value]) -> Result<String, Error> {
    let body = json!({
        "refUpdates": [{ "name": format!("refs/heads/{branch}"), "oldObjectId": parent }],
        "commits": [{ "comment": message, "changes": changes }],
    });
    let done = repo.call(ctx, "POST", "pushes", Some(body)).map_err(|e| match e {
        // Alguém moveu a branch entre a leitura e o push.
        e if e.code == codes::CONFLICT || e.message.contains("TF401028") => conflict(format!("a branch {branch} de {} mudou durante a publicação: tente de novo", repo.full())),
        e => e,
    })?;
    sha(&done["commits"][0]["commitId"], "commit")
}

/// Move, cria ou apaga uma branch, desde que ela ainda esteja em `from`.
fn move_branch(ctx: &Context, repo: &Repo, branch: &str, from: &str, to: &str) -> Result<(), Error> {
    let body = json!([{ "name": format!("refs/heads/{branch}"), "oldObjectId": from, "newObjectId": to }]);
    let done = repo.call(ctx, "POST", "refs", Some(body))?;
    let result = values(&done).first().unwrap_or(&Value::Null);
    if result["success"] == true {
        return Ok(());
    }
    let full = repo.full();
    Err(match result["updateStatus"].as_str() {
        Some("staleOldObjectId") => conflict(format!("a branch {branch} de {full} mudou durante a publicação: tente de novo")),
        Some("forcePushRequired") => Error::new(format!("refazer a branch {branch} de {full} pede a permissão Force push no Azure DevOps")),
        status => Error::new(format!(
            "o Azure DevOps não moveu a branch {branch} de {full}: {}",
            result["customMessage"].as_str().filter(|m| !m.is_empty()).or(status).unwrap_or("sem detalhes").chars().take(300).collect::<String>()
        )),
    })
}

/// `new` descende de `old`?
fn descends(ctx: &Context, repo: &Repo, new: &str, old: &str) -> Result<bool, Error> {
    let found = repo.get(ctx, &format!("commits/{new}/mergebases?otherCommitId={old}"))?;
    Ok(values(&found).iter().any(|c| c["commitId"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(old))))
}

fn root_of(ctx: &Context, repo: &Repo, commit: &str) -> Result<String, Error> {
    sha(&repo.get(ctx, &format!("commits/{commit}?changeCount=0"))?["treeId"], "árvore")
}

/// O começo do texto que cabe na descrição.
fn description(body: &str) -> String {
    if body.encode_utf16().count() <= DESCRIPTION {
        return body.to_owned();
    }
    let mark = "\n\n(cortado: o Azure DevOps aceita até 4000 caracteres)";
    let mut left = DESCRIPTION - mark.encode_utf16().count();
    let kept: String = body.chars().take_while(|c| match left.checked_sub(c.len_utf16()) {
        Some(rest) => { left = rest; true }
        None => false,
    }).collect();
    kept + mark
}

/// Os arquivos que saíram sem o bit de execução (ou com um que não deviam ter). Na atualização, só os novos: os outros já foram ditos.
fn wrong_modes(trees: &mut Trees, files: &[Value], published: &str, parent: &str, first: bool) -> Result<Vec<String>, Error> {
    let mut out = Vec::new();
    for file in files.iter().filter(|f| f["file"].is_string()) {
        let path = file["path"].as_str().unwrap_or_default();
        let wanted = file["executable"] == true;
        let before = trees.file(parent, path)?;
        // Um arquivo comum que continua comum não pede outra leitura.
        if !wanted && !before.as_ref().is_some_and(Entry::executable) {
            continue;
        }
        if trees.file(published, path)?.is_some_and(|now| now.executable() != wanted) && (first || before.is_none()) {
            out.push(path.to_owned());
        }
    }
    Ok(out)
}

fn warn_modes(ctx: &Context, repo: &Repo, number: u64, paths: &[String]) -> Result<(), Error> {
    let listed: Vec<String> = paths.iter().take(MAX_LISTED).map(|p| format!("- `{}`", p.replace('`', "'"))).collect();
    let more = paths.len().checked_sub(MAX_LISTED).filter(|n| *n > 0).map(|n| format!("\n- e mais {n}")).unwrap_or_default();
    let body = format!(
        "O agent-vision publicou estes arquivos sem a permissão de execução certa, que a API do Azure DevOps não grava. \
         Para corrigir, use `git update-index --chmod=+x <arquivo>` (ou `-x`) num clone e faça o push.\n\n{}{more}",
        listed.join("\n")
    );
    pulls::comment(ctx, repo, number, &body, Thread::Closed)
}

/// O PR aberto da branch no mesmo repositório.
fn open_from(ctx: &Context, repo: &Repo, branch: &str) -> Option<u64> {
    pulls::find(ctx, repo, branch, false).ok()?.iter().find_map(|p| p["number"].as_u64())
}

pub(super) fn publish(ctx: &Context, repo: &Repo, params: &Value) -> Result<Value, Error> {
    let text = |key: &str| params[key].as_str().unwrap_or_default();
    let (branch, start, parent) = (text("branch"), sha(&params["start"], "partida")?, sha(&params["parent"], "partida")?);
    let (full, existing) = (repo.full(), params["number"].as_u64());
    let files = params["files"].as_array().map(Vec::as_slice).unwrap_or_default();
    let about = repo.get(ctx, "").map_err(|e| Error::with_code(e.code, format!("{full}: {}", e.message)))?;
    let base = about["defaultBranch"].as_str().and_then(|b| b.strip_prefix("refs/heads/")).filter(|b| !b.is_empty())
        .ok_or_else(|| Error::new(format!("{full} não tem uma branch padrão no Azure DevOps")))?;
    if branch == base {
        return Err(conflict("a publicação não pode mover a branch padrão do repositório"));
    }
    // A branch de onde a tarefa partiu. Um PR que já existe continua na dele.
    let target = match text("base") {
        asked if asked.is_empty() || asked == base || existing.is_some() => base,
        asked if repo.branch(ctx, asked)?.is_some() => asked,
        asked => return Err(conflict(format!("a branch {asked}, de onde a tarefa partiu, não está em {full}: publique-a no Azure DevOps e tente de novo"))),
    };
    let start_root = root_of(ctx, repo, &start).map_err(|e| if e.code == codes::NOT_FOUND {
        conflict(format!("o commit de onde a tarefa partiu (@{}) não está em {full}: publique a branch do projeto no Azure DevOps e tente de novo", short(&start)))
    } else { e })?;
    let parent_root = if parent == start { start_root.clone() } else { root_of(ctx, repo, &parent)? };
    let current = repo.branch(ctx, branch)?;
    let rebuild = params["rebuild"] == true;
    if let Some(current) = &current {
        match params["expected"].as_str() {
            Some(expected) if current.eq_ignore_ascii_case(expected) => {}
            Some(_) => return Err(conflict(format!(
                "a branch {branch} de {full} tem commits que não saíram daqui (@{}): integre-os no PR ou apague a branch antes de publicar de novo",
                short(current)
            ))),
            None => return Err(conflict(format!("a branch {branch} já existe em {full} (@{}): apague-a ou vincule o pull request dela", short(current)))),
        }
        if *current != parent && !rebuild && !descends(ctx, repo, &parent, current)? {
            return Err(conflict(format!("publicar tiraria commits da branch {branch} de {full} (@{})", short(current))));
        }
    }

    let mut trees = Trees { ctx, repo, read: HashMap::new() };
    let changes = changes(ctx, repo, &mut trees, files, &start_root, &parent_root)?;
    let commit = if changes.is_empty() {
        if existing.is_none() {
            return Err(invalid("a publicação não muda nenhum arquivo"));
        }
        // Só falta a branch chegar ao pai, se já não está nele.
        if current.as_deref() != Some(&parent) {
            move_branch(ctx, repo, branch, current.as_deref().unwrap_or(NONE), &parent)?;
        }
        parent.clone()
    } else {
        match current.as_deref().filter(|current| *current != parent) {
            None => push(ctx, repo, branch, &parent, &params["message"], &changes)?,
            Some(current) => {
                let temporary = format!("{branch}-av-{}", short(&parent));
                // A de uma tentativa que parou no meio.
                if let Some(left) = repo.branch(ctx, &temporary)? {
                    move_branch(ctx, repo, &temporary, &left, NONE)?;
                }
                let commit = push(ctx, repo, &temporary, &parent, &params["message"], &changes)?;
                let moved = move_branch(ctx, repo, branch, current, &commit);
                if let Err(e) = move_branch(ctx, repo, &temporary, &commit, NONE) {
                    ctx.warn(format!("a branch temporária {temporary} de {full} não foi apagada: {}", e.message));
                }
                moved?;
                commit
            }
        }
    };

    let number = match existing {
        Some(number) => number,
        None => {
            let title: String = text("title").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TITLE).collect();
            let body = json!({
                "sourceRefName": format!("refs/heads/{branch}"), "targetRefName": format!("refs/heads/{target}"),
                "title": title, "description": description(text("body")),
            });
            let opened = repo.call(ctx, "POST", "pullrequests", Some(body))
                .and_then(|made| made["pullRequestId"].as_u64().ok_or_else(|| Error::new("o Azure DevOps não devolveu o número do pull request")));
            match opened {
                Ok(number) => number,
                // O pedido pode ter chegado mesmo com a resposta perdida.
                Err(e) => match open_from(ctx, repo, branch) {
                    Some(number) => number,
                    None => {
                        // Sem o PR, a branch que ficasse faria a próxima tentativa parar.
                        if let Err(left) = move_branch(ctx, repo, branch, &commit, NONE) {
                            ctx.warn(format!("a branch {branch} de {full} ficou sem pull request: {}", left.message));
                        }
                        return Err(e);
                    }
                },
            }
        }
    };
    // Já está publicado: o que falhar daqui em diante só vai para o log.
    let told = root_of(ctx, repo, &commit)
        .and_then(|published| wrong_modes(&mut trees, files, &published, &parent_root, parent == start))
        .and_then(|paths| if paths.is_empty() { Ok(()) } else { warn_modes(ctx, repo, number, &paths) });
    if let Err(e) = told {
        ctx.warn(format!("permissão de execução dos arquivos do pull request {number}: {}", e.message));
    }
    Ok(json!({ "number": number, "commit": commit, "url": format!("{}/pullrequest/{number}", repo.web()) }))
}
