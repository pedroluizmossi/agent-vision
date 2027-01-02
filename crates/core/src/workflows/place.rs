//! Onde cada passo trabalha e o trabalho isolado que chega a ele.
//!
//! **O trabalho isolado segue as dependências:** quem vem depois de um passo com `worktree: true` enxerga o que ele
//! mudou, também através de uma confirmação, de um `reduce` ou de um passo pulado.
//!
//! - `worktree: true`: uma worktree própria ([`Place::Own`]), que nasce com o trabalho isolado que chega ao passo, junto;
//! - sem `worktree`: a worktree do único trabalho isolado que chega ([`Place::Follow`]) ou, sem nenhum, a pasta do
//!   projeto. Com mais de um (dois passos, ou um laço, que abre uma por item) não há como adivinhar, e a validação pede
//!   para escolher ([`is_ambiguous`]);
//! - `worktree: false`: a pasta do projeto, sem ver o que está isolado;
//! - com `machine` e escrita (ADR 0130), o passo que iria para a pasta do projeto ganha uma worktree própria.
//!
//! O `command` segue a mesma regra e pode dizer de quem é a worktree (`worktree: <passo>`). As contas são puras: a
//! validação as faz pelo que o arquivo diz e quem executa, pelo que cada passo deixou de fato ([`incoming`]).

use std::collections::BTreeSet;

use super::spec::{StepKind, Workflow};
use super::validate::Graph;

/// Onde um passo trabalha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// A pasta do projeto.
    Project,
    /// Uma worktree própria.
    Own,
    /// A worktree de um passo anterior.
    Follow,
}

/// O trabalho isolado que chega a cada passo: os passos que o deixaram, na ordem do arquivo, sem os que outro da lista
/// já contém (o que partiu de uma worktree leva o trabalho dela). `isolates(i, chega)` diz se o passo `i`, com o que chega
/// a ele, deixa o trabalho numa worktree própria; quem não deixa passa adiante o que recebeu.
pub fn incoming(steps: usize, graph: &Graph, mut isolates: impl FnMut(usize, &[usize]) -> bool) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); steps];
    let mut own = vec![false; steps];
    // O que a worktree de cada passo já contém, direta ou indiretamente.
    let mut within: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); steps];
    for &i in graph.waves().iter().flatten() {
        let mut found = BTreeSet::new();
        for &d in graph.deps(i) {
            if own[d] {
                found.insert(d);
            } else {
                found.extend(&out[d]);
            }
        }
        let contained: BTreeSet<usize> = found.iter().flat_map(|d| within[*d].iter().copied()).collect();
        out[i] = found.difference(&contained).copied().collect();
        own[i] = isolates(i, &out[i]);
        within[i] = found.union(&contained).copied().collect();
    }
    out
}

/// O trabalho isolado que chega a cada passo, pelo que o arquivo diz.
pub fn declared(w: &Workflow, graph: &Graph) -> Vec<Vec<usize>> {
    incoming(w.steps.len(), graph, |i, from| match w.steps[i].agent() {
        Some(agent) => agent.worktree.unwrap_or_else(|| is_ambiguous(w, from) || (from.is_empty() && agent.writes_away())),
        None => false,
    })
}

/// Chega mais de um trabalho isolado: de dois passos ou de um laço, que abre uma worktree por item.
pub fn is_ambiguous(w: &Workflow, from: &[usize]) -> bool {
    from.len() > 1 || from.iter().any(|j| w.steps[*j].for_each.is_some())
}

/// Onde cada passo trabalha. Só diz algo de quem tem pasta (`agent` e `command`).
pub fn places(w: &Workflow, graph: &Graph) -> Vec<Place> {
    let declared = declared(w, graph);
    let follow = |i: usize| if declared[i].is_empty() { Place::Project } else { Place::Follow };
    w.steps
        .iter()
        .enumerate()
        .map(|(i, step)| match &step.kind {
            StepKind::Agent(agent) => match agent.worktree {
                Some(true) => Place::Own,
                Some(false) => Place::Project,
                None if declared[i].is_empty() && agent.writes_away() => Place::Own,
                None => follow(i),
            },
            StepKind::Command(command) if command.worktree.is_some() => Place::Follow,
            StepKind::Command(_) => follow(i),
            _ => Place::Project,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::parse;

    fn read(steps: &str) -> (Workflow, Graph) {
        let w = parse(&format!("version: 3\nname: teste\nsteps:\n{steps}")).unwrap();
        let graph = Graph::build(&w);
        (w, graph)
    }

    /// Os ids dos passos cujo trabalho isolado chega ao passo `id`, e onde ele trabalha.
    fn of(steps: &str, id: &str) -> (Vec<String>, Place) {
        let (w, graph) = read(steps);
        let i = w.step_index(id).unwrap();
        (declared(&w, &graph)[i].iter().map(|j| w.steps[*j].id.clone()).collect(), places(&w, &graph)[i])
    }

    #[test]
    fn quem_vem_depois_continua_na_mesma_worktree() {
        let steps = "  - {id: a, agent: codex, prompt: x, worktree: true}\n  - {id: ok, type: confirm, message: pode?}\n  - {id: b, agent: codex, prompt: x}\n  - {id: c, agent: codex, prompt: x}\n";
        assert_eq!(of(steps, "a"), (vec![], Place::Own));
        assert_eq!(of(steps, "b"), (vec!["a".to_owned()], Place::Follow), "a confirmação passa adiante");
        assert_eq!(of(steps, "c"), (vec!["a".to_owned()], Place::Follow), "quem segue não abre outra");
        // Sem nada isolado antes, ou pedindo a pasta do projeto.
        assert_eq!(of("  - {id: a, agent: codex, prompt: x}\n  - {id: b, agent: codex, prompt: x}\n", "b"), (vec![], Place::Project));
        let steps = "  - {id: a, agent: codex, prompt: x, worktree: true}\n  - {id: b, agent: codex, prompt: x, worktree: false}\n  - {id: c, agent: codex, prompt: x}\n";
        assert_eq!(of(steps, "b").1, Place::Project);
        assert_eq!(of(steps, "c"), (vec!["a".to_owned()], Place::Follow), "quem não isola passa adiante o que recebeu");
    }

    #[test]
    fn quem_escreve_em_outra_maquina_nunca_usa_a_pasta_do_projeto() {
        let full = "  - {id: a, agent: codex, prompt: x, machine: perto, permission: full}\n  - {id: b, agent: codex, prompt: x}\n";
        assert_eq!(of(full, "a"), (vec![], Place::Own));
        assert_eq!(of(full, "b"), (vec!["a".to_owned()], Place::Follow), "o seguinte, daqui, continua nela");
        let reads = "  - {id: a, agent: codex, prompt: x, machine: perto}\n  - {id: b, agent: codex, prompt: x}\n";
        assert_eq!((of(reads, "a").1, of(reads, "b")), (Place::Project, (vec![], Place::Project)));
        let after = "  - {id: a, agent: codex, prompt: x, worktree: true}\n  - {id: b, agent: codex, prompt: x, machine: perto, permission: full}\n";
        assert_eq!(of(after, "b"), (vec!["a".to_owned()], Place::Follow));
    }

    #[test]
    fn dois_trabalhos_isolados_pedem_uma_escolha() {
        let steps = |c: &str| {
            format!("  - {{id: a, agent: codex, prompt: x, worktree: true, needs: []}}\n  - {{id: b, agent: codex, prompt: x, worktree: true, needs: []}}\n  - {{id: c, agent: codex, prompt: x, needs: [a, b]{c}}}\n")
        };
        let (w, graph) = read(&steps(""));
        assert!(is_ambiguous(&w, &declared(&w, &graph)[2]));
        assert_eq!(of(&steps(", worktree: true"), "c"), (vec!["a".to_owned(), "b".to_owned()], Place::Own));
        assert_eq!(of(&steps(", worktree: false"), "c").1, Place::Project);
        // Um laço abre uma worktree por item: mesmo sozinho, é mais de um trabalho.
        let each = "  - {id: a, agent: codex, prompt: x, worktree: true, for_each: \"{{ inputs.l }}\", max_items: 3}\n  - {id: b, agent: codex, prompt: x}\n";
        let w = parse(&format!("version: 3\nname: teste\ninputs:\n  - {{id: l}}\nsteps:\n{each}")).unwrap();
        let graph = Graph::build(&w);
        assert!(is_ambiguous(&w, &declared(&w, &graph)[1]));
    }

    #[test]
    fn quem_partiu_do_trabalho_de_outro_ja_o_contem() {
        // `d` cita os três, mas `b` e `c` partiram de `a`.
        let steps = "  - {id: a, agent: codex, prompt: x, worktree: true, needs: []}\n  - {id: b, agent: codex, prompt: x, worktree: true, needs: [a]}\n  - {id: c, agent: codex, prompt: x, worktree: true, needs: [a]}\n  - {id: d, agent: codex, prompt: x, worktree: true, needs: [a, b, c]}\n  - {id: e, agent: codex, prompt: x, needs: [a, d]}\n";
        assert_eq!(of(steps, "d").0, ["b", "c"]);
        assert_eq!(of(steps, "e"), (vec!["d".to_owned()], Place::Follow));
    }

    #[test]
    fn o_que_chega_segue_o_que_cada_passo_deixou_de_fato() {
        let (w, graph) = read("  - {id: a, agent: codex, prompt: x, worktree: true}\n  - {id: b, agent: codex, prompt: x, worktree: true}\n  - {id: c, agent: codex, prompt: x}\n");
        // `b` foi pulado e não abriu nada: a `c` chega o trabalho de `a`.
        assert_eq!(incoming(w.steps.len(), &graph, |i, _| i == 0)[2], [0]);
        assert_eq!(incoming(w.steps.len(), &graph, |i, _| i < 2)[2], [1]);
        assert!(incoming(w.steps.len(), &graph, |_, _| false)[2].is_empty());
    }
}
