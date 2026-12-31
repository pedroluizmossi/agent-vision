//! Os modelos de partida do «Novo workflow», em português e em inglês: arquivos YAML comuns, embutidos no binário.
//!
//! **Todo modelo roda como está** (o teste os valida): escolhe o modelo pelo nível, e nunca cita uma CLI ou um plugin que a
//! pessoa pode não ter. Os `orchestrate-*` são também as receitas do **Orquestrar** (`app/src/lib/recipes.ts`), que guarda a cópia
//! com o id do modelo no nome. O texto vira um arquivo dela na criação; daí em diante, mudar o modelo não muda o que ela tem.

use serde::{Deserialize, Serialize};

use super::parse;

/// O idioma do texto dos modelos.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateLanguage {
    #[default]
    Pt,
    En,
}

/// Os modelos, na ordem em que a tela mostra: o id e o YAML em português e em inglês.
macro_rules! templates {
    ($($id:literal),* $(,)?) => {
        &[$(($id, include_str!(concat!("templates/pt/", $id, ".yaml")), include_str!(concat!("templates/en/", $id, ".yaml")))),*]
    };
}

const TEMPLATES: &[(&str, &str, &str)] =
    templates![
    "blank", "propose-apply", "build-review", "orchestrate-fast", "orchestrate-standard", "orchestrate-strict", "two-readings", "review-changes",
];

/// Um modelo, como a tela mostra. Criar a partir dele é mandar o `source` com o nome escolhido.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkflowTemplate {
    #[ts(type = "string")]
    pub id: &'static str,
    pub title: String,
    pub description: String,
    pub steps: usize,
    #[ts(type = "string")]
    pub source: &'static str,
}

pub fn templates(language: TemplateLanguage) -> Vec<WorkflowTemplate> {
    TEMPLATES
        .iter()
        .filter_map(|(id, pt, en)| {
            let source = match language {
                TemplateLanguage::Pt => *pt,
                TemplateLanguage::En => *en,
            };
            let workflow = parse(source).ok()?;
            Some(WorkflowTemplate {
                id,
                title: workflow.title.unwrap_or_default(),
                description: workflow.description.unwrap_or_default(),
                steps: workflow.steps.len(),
                source,
            })
        })
        .collect()
}

/// Troca o `name:` do topo do YAML por `name`, ou o acrescenta depois do `version:`. Só mexe em linha sem recuo; o texto
/// sem nenhum dos dois fica como está, e a validação aponta.
pub fn with_name(source: &str, name: &str) -> String {
    // Cada linha com o próprio fim: um arquivo editado em dois sistemas mistura os dois.
    let mut lines: Vec<String> = source.split_inclusive('\n').map(str::to_owned).collect();
    let bom = |line: &str| if line.starts_with('\u{feff}') { "\u{feff}" } else { "" };
    let end = |line: &str| if line.ends_with("\r\n") { "\r\n" } else if line.ends_with('\n') { "\n" } else { "" };
    let top = |line: &str, key: &str| line.trim_start_matches('\u{feff}').strip_prefix(key).is_some_and(|rest| rest.starts_with(':'));
    if let Some(line) = lines.iter_mut().find(|l| top(l, "name")) {
        *line = format!("{}name: {name}{}", bom(line), end(line));
    } else if let Some(at) = lines.iter().position(|l| top(l, "version")) {
        let eol = end(&lines[at]);
        if eol.is_empty() {
            lines.push(format!("\nname: {name}"));
        } else {
            lines.insert(at + 1, format!("name: {name}{eol}"));
        }
    }
    lines.concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::check;

    #[test]
    fn todo_modelo_valida_nos_dois_idiomas() {
        let (pt, en) = (templates(TemplateLanguage::Pt), templates(TemplateLanguage::En));
        assert_eq!((pt.len(), en.len()), (TEMPLATES.len(), TEMPLATES.len()), "todo modelo é lido");
        assert_eq!(pt[0].id, "blank", "o em branco vem primeiro");
        for (pt, en) in pt.iter().zip(&en) {
            assert_eq!((pt.id, pt.steps), (en.id, en.steps), "o mesmo fluxo nos dois idiomas");
            for template in [pt, en] {
                let source = with_name(template.source, "meu-fluxo");
                assert_eq!(check(&source), [], "{}: sem erro nem aviso", template.id);
                assert_eq!(parse(&source).unwrap().name, "meu-fluxo", "{}", template.id);
                assert!(!template.title.is_empty() && !template.description.is_empty(), "{}", template.id);
            }
        }
    }

    #[test]
    fn trocar_o_nome_mexe_so_no_topo() {
        let src = "version: 3\nname: velho\nsteps:\n  - id: a\n    name: passo\n";
        assert_eq!(with_name(src, "novo"), "version: 3\nname: novo\nsteps:\n  - id: a\n    name: passo\n");
        assert_eq!(with_name("version: 3\nsteps: []\n", "novo"), "version: 3\nname: novo\nsteps: []\n");
        assert_eq!(with_name("version: 3\r\nname: x\r\n", "y"), "version: 3\r\nname: y\r\n");
        assert_eq!(with_name("version: 3\nname: x\nsteps: []\r\n", "y"), "version: 3\nname: y\nsteps: []\r\n", "fins de linha misturados");
        assert_eq!(with_name("\u{feff}name: x\nversion: 3", "y"), "\u{feff}name: y\nversion: 3");
        assert_eq!(with_name("steps: []\nversion: 3", "y"), "steps: []\nversion: 3\nname: y");
        assert_eq!(with_name("steps: []\n", "y"), "steps: []\n", "sem topo conhecido, nada muda");
        assert_eq!(with_name("names: 1\nversion: 3\n", "y"), "names: 1\nversion: 3\nname: y\n");
    }
}
