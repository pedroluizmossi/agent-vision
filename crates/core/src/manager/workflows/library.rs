//! A biblioteca de workflows: os arquivos de `<dados>/workflows`, lidos, conferidos e gravados (a execução fica em
//! `manager/workflows.rs`).
//!
//! - **Só a pessoa grava** (rotas do token mestre): o que está nesta pasta roda com o acesso que o próprio arquivo pede.
//! - **Gravar aceita texto com erro.** O editor salva o que está no meio; quem recusa o arquivo com erro é o começo da
//!   execução, e a lista mostra o que falta.
//! - **Nada some em silêncio:** criar nunca substitui, gravar por cima de um arquivo que mudou desde que a pessoa o abriu
//!   (`base`) é recusado, e o arquivo que não dá para ler aparece na lista com o motivo.
//! - O arquivo é trocado de uma vez (`rename`). Apagar não mexe nas execuções: cada uma tem a própria cópia do texto.

use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use serde::Serialize;
use uuid::Uuid;

use super::invalid;
use crate::manager::{Manager, ManagerError, Result};
use crate::model::BusMessage;
use crate::workflows::{self, Diagnostic, Input, Permission, Severity, Workflow, templates};

/// Extensões aceitas, na ordem de procura; o arquivo novo leva a primeira.
const EXTENSIONS: [&str; 2] = ["yaml", "yml"];

/// Um workflow guardado pelo daemon.
#[derive(Debug, Clone)]
pub struct WorkflowFile {
    pub name: String,
    pub source: String,
}

impl WorkflowFile {
    /// O hash do texto, que o editor devolve ao gravar ([`Manager::save_workflow`]).
    pub fn hash(&self) -> String {
        workflows::run::sha256_hex(&self.source)
    }
}

/// Um workflow na lista ([`Manager::workflows`]).
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkflowInfo {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
    /// O comando da conversa que o roda.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub command: Option<workflows::CommandSpec>,
    pub inputs: Vec<Input>,
    pub steps: usize,
    /// O maior acesso que algum passo pede.
    pub permission: Permission,
    /// Os erros que impedem o workflow de rodar; vazio quando ele roda.
    pub errors: Vec<Diagnostic>,
}

/// Nome de workflow: minúsculas, dígitos e hífen, até 64, começando por letra ou dígito.
fn valid_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// O nome do workflow de um arquivo `.yaml`/`.yml`.
fn workflow_stem(file: &str) -> Option<String> {
    let (stem, ext) = file.rsplit_once('.')?;
    (EXTENSIONS.contains(&ext) && valid_name(stem)).then(|| stem.to_owned())
}

/// Um problema do arquivo que não vem das regras do texto.
fn problem(code: &'static str, message: String, fix: &str) -> Diagnostic {
    Diagnostic { code, severity: Severity::Error, message, fix: fix.to_owned(), path: String::new(), line: 0, col: 0 }
}

/// O `name` escrito no arquivo diferente do nome do arquivo.
pub(super) fn name_mismatch(w: &Workflow, file: &str) -> Option<Diagnostic> {
    (w.name != file).then(|| {
        let message = format!("o `name` do arquivo é `{}`, mas o arquivo se chama `{file}`", w.name);
        let pos = w.pos("name");
        let found = problem("name_mismatch", message, &format!("Use `name: {file}` ou renomeie o arquivo."));
        Diagnostic { path: "name".into(), line: pos.line, col: pos.col, ..found }
    })
}

/// Lê um arquivo aberto com o teto de tamanho do parser.
fn read_capped(mut file: impl Read, name: &str) -> Result<String> {
    let mut bytes = Vec::new();
    file.by_ref().take(workflows::MAX_FILE_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(anyhow::Error::from)?;
    if bytes.len() > workflows::MAX_FILE_BYTES {
        return Err(too_big(name));
    }
    String::from_utf8(bytes).map_err(|_| invalid(format!("o workflow {name} não é texto UTF-8")))
}

fn too_big(name: &str) -> ManagerError {
    invalid(format!("o workflow {name} passa de {} KiB", workflows::MAX_FILE_BYTES / 1024))
}

/// Grava `source` em `path` de uma vez: quem lê vê o texto antigo inteiro ou o novo inteiro.
fn write_file(path: &Path, source: &str) -> Result<()> {
    // Num link, troca o arquivo de destino, e o link continua lá.
    let path = &crate::paths::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let temp = path.with_file_name(format!(".av-{}.tmp", Uuid::new_v4()));
    let written = std::fs::write(&temp, source).and_then(|()| std::fs::rename(&temp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    Ok(written.map_err(anyhow::Error::from)?)
}

impl Manager {
    /// Os workflows guardados pelo daemon, em ordem de nome. O arquivo de um repositório nunca entra sozinho: só copiado
    /// para cá pela pessoa.
    pub fn workflows(&self) -> Result<Vec<WorkflowInfo>> {
        let entries = match std::fs::read_dir(self.workflows_dir()) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(anyhow::Error::from(e).into()),
        };
        let mut names: Vec<String> = entries
            .filter_map(|e| e.ok())
            // Pelo destino: o arquivo pode ser um link (dotfiles), que roda como os outros.
            .filter(|e| std::fs::metadata(e.path()).is_ok_and(|m| m.is_file()))
            .filter_map(|e| workflow_stem(e.file_name().to_str()?))
            .collect();
        names.sort();
        names.dedup();
        Ok(names.into_iter().map(|name| self.workflow_info(name)).collect())
    }

    /// O que a lista mostra de um arquivo: título, entradas, passos e o que o impede de rodar.
    fn workflow_info(&self, name: String) -> WorkflowInfo {
        let (workflow, diagnostics) = match self.workflow_file(&name) {
            Ok(file) => self.examine(Some(&name), &file.source),
            Err(e) => (None, vec![problem("unreadable", e.to_string(), "Confira o arquivo na pasta de workflows.")]),
        };
        let w = workflow.unwrap_or_default();
        WorkflowInfo {
            name,
            steps: w.steps.len(),
            permission: w.max_permission(),
            title: w.title,
            description: w.description,
            command: w.command,
            inputs: w.inputs,
            errors: diagnostics.into_iter().filter(Diagnostic::is_error).collect(),
        }
    }

    /// Lê e confere um texto: o workflow, se deu para ler, e todos os problemas.
    fn examine(&self, name: Option<&str>, source: &str) -> (Option<Workflow>, Vec<Diagnostic>) {
        let workflow = match workflows::parse(source) {
            Ok(workflow) => workflow,
            Err(diagnostics) => return (None, diagnostics),
        };
        let mut found = workflows::validate(&workflow);
        found.extend(name.and_then(|name| name_mismatch(&workflow, name)));
        found.extend(self.unavailable(&workflow));
        (Some(workflow), found)
    }

    /// Todos os problemas de um texto, como o editor os mostra; com `name`, também o do nome do arquivo.
    pub fn check_workflow(&self, name: Option<&str>, source: &str) -> Vec<Diagnostic> {
        self.examine(name, source).1
    }

    /// Os passos que este daemon não executa: recusar no começo é melhor que falhar no meio, depois de gastar com os passos
    /// de agent.
    pub(super) fn unavailable(&self, w: &Workflow) -> Vec<Diagnostic> {
        let Some(port) = self.workflow_steps() else { return Vec::new() };
        let external = w.steps.iter().enumerate().filter(|(_, step)| step.runs_in_daemon() && !port.runs(&step.kind));
        external
            .map(|(i, step)| {
                let path = format!("steps[{i}]");
                let pos = w.pos(&path);
                let message = format!("o passo `{}` é do tipo `{}`, que este daemon ainda não executa", step.id, step.kind.as_str());
                let fix = "Faça isso num passo de agent ou pela ferramenta de um plugin (`type: tool`).";
                Diagnostic { path, line: pos.line, col: pos.col, ..problem("step_unavailable", message, fix) }
            })
            .collect()
    }

    /// O arquivo do workflow `name`, com a extensão que ele tem; `None` se não existe.
    fn workflow_path(&self, name: &str) -> Result<Option<PathBuf>> {
        if !valid_name(name) {
            return Err(invalid(format!("nome de workflow inválido: {name} (use minúsculas, números e hífen, até 64)")));
        }
        let dir = self.workflows_dir();
        Ok(EXTENSIONS.iter().map(|ext| dir.join(format!("{name}.{ext}"))).find(|path| path.symlink_metadata().is_ok()))
    }

    /// O workflow `name` guardado pelo daemon.
    pub fn workflow_file(&self, name: &str) -> Result<WorkflowFile> {
        let missing = || ManagerError::WorkflowNotFound(format!("workflow não encontrado: {name}"));
        let path = self.workflow_path(name)?.ok_or_else(missing)?;
        let file = std::fs::File::open(path).map_err(|e| match e.kind() {
            ErrorKind::NotFound => missing(),
            _ => anyhow::Error::from(e).into(),
        })?;
        Ok(WorkflowFile { name: name.to_owned(), source: read_capped(file, name)? })
    }

    /// Cria o workflow `name` com o texto `source` (de um modelo ou de uma cópia), já com o `name:` certo. Nunca substitui.
    pub fn create_workflow(&self, name: &str, source: &str) -> Result<WorkflowFile> {
        let file = WorkflowFile { name: name.to_owned(), source: templates::with_name(source, name) };
        check_size(&file)?;
        {
            let _writing = self.inner.workflows.library.lock().unwrap();
            if self.workflow_path(name)?.is_some() {
                return Err(ManagerError::Conflict(format!("já existe um workflow chamado {name}")));
            }
            let dir = self.workflows_dir();
            std::fs::create_dir_all(&dir).map_err(anyhow::Error::from)?;
            write_file(&dir.join(format!("{name}.{}", EXTENSIONS[0])), &file.source)?;
        }
        self.publish(BusMessage::WorkflowsChanged);
        Ok(file)
    }

    /// Grava o texto de um workflow que já existe. Com `base` (o hash do texto que a pessoa abriu), recusa se o arquivo
    /// mudou desde então: outra janela ou outro editor gravou no meio.
    pub fn save_workflow(&self, name: &str, source: &str, base: Option<&str>) -> Result<WorkflowFile> {
        let file = WorkflowFile { name: name.to_owned(), source: source.to_owned() };
        check_size(&file)?;
        {
            let _writing = self.inner.workflows.library.lock().unwrap();
            let current = self.workflow_file(name)?;
            if base.is_some_and(|base| base != current.hash()) {
                return Err(ManagerError::Conflict(format!("o workflow {name} mudou desde que você o abriu")));
            }
            let path = self.workflow_path(name)?.expect("acabou de ser lido");
            write_file(&path, source)?;
        }
        self.publish(BusMessage::WorkflowsChanged);
        Ok(file)
    }

    pub fn delete_workflow(&self, name: &str) -> Result<()> {
        {
            let _writing = self.inner.workflows.library.lock().unwrap();
            let missing = || ManagerError::WorkflowNotFound(format!("workflow não encontrado: {name}"));
            std::fs::remove_file(self.workflow_path(name)?.ok_or_else(missing)?).map_err(anyhow::Error::from)?;
        }
        self.publish(BusMessage::WorkflowsChanged);
        Ok(())
    }
}

fn check_size(file: &WorkflowFile) -> Result<()> {
    if file.source.len() > workflows::MAX_FILE_BYTES { Err(too_big(&file.name)) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::templates::{TemplateLanguage, templates};

    const YAML: &str = "version: 3\nname: ler\nsteps:\n  - {id: a, agent: claude, prompt: leia}\n";

    fn manager() -> (Manager, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let mgr = Manager::new(crate::Store::in_memory().unwrap()).unwrap();
        mgr.set_workflows_dir(dir.path().join("workflows"));
        (mgr, dir)
    }

    #[test]
    fn cria_grava_e_apaga_sem_substituir_nada() {
        let (mgr, dir) = manager();
        let mut bus = mgr.subscribe();
        assert!(mgr.workflows().unwrap().is_empty(), "sem a pasta, a lista é vazia");
        let blank = templates(TemplateLanguage::Pt)[0].source;
        let created = mgr.create_workflow("meu-fluxo", blank).unwrap();
        assert!(created.source.contains("\nname: meu-fluxo\n"), "{}", created.source);
        assert!(matches!(bus.try_recv(), Ok(BusMessage::WorkflowsChanged)));
        let listed = mgr.workflows().unwrap();
        assert_eq!((listed[0].name.as_str(), listed[0].steps, listed[0].errors.len()), ("meu-fluxo", 1, 0));
        assert_eq!(listed[0].permission, Permission::ReadOnly);

        // Criar não substitui, nem com a outra extensão.
        assert!(matches!(mgr.create_workflow("meu-fluxo", YAML), Err(ManagerError::Conflict(_))));
        std::fs::write(dir.path().join("workflows/ler.yml"), YAML).unwrap();
        assert!(matches!(mgr.create_workflow("ler", YAML), Err(ManagerError::Conflict(_))));
        for bad in ["", "Maiusculo", "../fora", "com espaço", "-x", &"a".repeat(65)] {
            assert!(matches!(mgr.create_workflow(bad, YAML), Err(ManagerError::Invalid(_))), "{bad}");
        }

        // O texto com erro é gravado, e a lista diz o que falta. A extensão do arquivo fica.
        let base = mgr.workflow_file("ler").unwrap().hash();
        mgr.save_workflow("ler", "version: 3\nname: ler\nsteps: []\n", Some(&base)).unwrap();
        assert!(!mgr.workflows().unwrap()[0].errors.is_empty());
        assert!(!dir.path().join("workflows/ler.yaml").exists());
        // Quem abriu o texto de antes não apaga o que foi gravado depois; sem `base`, a pessoa decidiu gravar por cima.
        assert!(matches!(mgr.save_workflow("ler", YAML, Some(&base)), Err(ManagerError::Conflict(_))));
        mgr.save_workflow("ler", YAML, None).unwrap();
        assert_eq!(mgr.workflow_file("ler").unwrap().source, YAML);
        assert!(matches!(mgr.save_workflow("nenhum", YAML, None), Err(ManagerError::WorkflowNotFound(_))));
        let big = "#".repeat(workflows::MAX_FILE_BYTES + 1);
        assert!(matches!(mgr.save_workflow("ler", &big, None), Err(ManagerError::Invalid(_))));

        mgr.delete_workflow("ler").unwrap();
        assert!(matches!(mgr.delete_workflow("ler"), Err(ManagerError::WorkflowNotFound(_))));
        let left: Vec<_> = std::fs::read_dir(dir.path().join("workflows")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["meu-fluxo.yaml"], "sem arquivo temporário para trás");
    }

    #[cfg(unix)]
    #[test]
    fn o_link_para_um_workflow_aparece_na_lista_e_continua_link_ao_gravar() {
        let (mgr, dir) = manager();
        let folder = dir.path().join("workflows");
        std::fs::create_dir(&folder).unwrap();
        let target = dir.path().join("dotfiles.yaml");
        std::fs::write(&target, YAML).unwrap();
        std::os::unix::fs::symlink(&target, folder.join("ler.yaml")).unwrap();
        assert_eq!(mgr.workflows().unwrap().len(), 1);
        let changed = YAML.replace("leia", "releia");
        mgr.save_workflow("ler", &changed, None).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), changed);
        assert!(folder.join("ler.yaml").symlink_metadata().unwrap().is_symlink());
    }

    #[test]
    fn a_lista_mostra_o_arquivo_que_nao_da_para_ler() {
        let (mgr, dir) = manager();
        let folder = dir.path().join("workflows");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("binario.yaml"), [0xff, 0xfe, 0x00]).unwrap();
        std::fs::write(folder.join("ler.yaml"), YAML.replace("name: ler", "name: outro")).unwrap();
        std::fs::write(folder.join("Nome Errado.yaml"), YAML).unwrap();
        let codes: Vec<_> = mgr.workflows().unwrap().into_iter().map(|w| (w.name, w.errors[0].code)).collect();
        assert_eq!(codes, [("binario".to_owned(), "unreadable"), ("ler".to_owned(), "name_mismatch")]);
        assert!(mgr.check_workflow(None, &YAML.replace("name: ler", "name: outro")).iter().all(|d| d.code != "name_mismatch"));
    }
}
