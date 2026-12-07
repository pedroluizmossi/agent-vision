//! Transições de estado puras do bot de documentação: o PR que muda (commit novo, merge, fechamento, release), as
//! lacunas que atravessam as análises e quando publicar. Sem banco nem rede: quem lê e grava é o manager.
//!
//! Regras:
//! - **Evento repetido não faz nada** (como a política de PR do Orca): o mesmo head SHA, sem diferenciar
//!   maiúsculas, não muda o pedido, e [`observe_pull`] devolve `None` quando nada mudou.
//! - **Em produção não volta:** `released` fica e `merged` só anda para `released`. `closed_unmerged` só volta se o
//!   PR aparecer aberto (ou mesclado) de novo no GitHub: foi reaberto, e [`reopen`] desfaz o que o fechamento fez
//!   nas lacunas.
//! - **A lacuna casa entre análises pelo fingerprint** ([`fingerprint`]: destino, arquivo e assunto normalizados) e,
//!   se o modelo mudou o nome do assunto, pela mesma citação no mesmo arquivo. Assim um commit novo reconfirma a
//!   lacuna em vez de abrir outra.
//! - **Variação do modelo não fecha lacuna:** a lacuna que a análise não reapontou só vira `done` quando o código
//!   confere que a citação sumiu do destino.
//! - **Tarefa em andamento nunca é reescrita:** se o fato exigido mudou de verdade (com evidência conferida e outro
//!   valor, não o mesmo dito de outro jeito: [`same_value`]) e a lacuna já está em edição, ela vira `stale` com uma
//!   nota e o usuário decide.
//! - **Vale o vínculo atual, pelo mais restritivo** ([`effective_link`]) com a cópia guardada na lacuna.
//! - **A vigia só relê o que espera algo** ([`watch_due`]): PR aberto, edição ou PR publicado em andamento, ou a
//!   release que uma lacuna espera ([`release_due`], com intervalo maior depois de um dia mesclado).
//! - **Destino não consultado preserva:** as lacunas de um destino `unreachable` (ou fora da análise) ficam intactas.
//! - **Uma edição por arquivo por vez** ([`overlap`]): lacunas pendentes que se cruzam no mesmo arquivo esperam a
//!   mais antiga, e valores incompatíveis para o mesmo assunto viram conflito.
//! - Versão: [`observe_pull`] soma 1 em `version` quando muda o pedido; as funções das lacunas não mexem em
//!   `version` (quem grava confere e soma) e põem `updated_at = now` só no que mudou.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::pr::PullState;
use super::report::{hex, normalize_path, squash};
use super::{
    Analysis, BotEventKind, BotLink, CoverageState, DocRequest, Fact, Gap, GapState, PublishWhen, PublishedState, Report,
    RequestState,
};

/// Minúscula, sem acento e só com letras e números separados por um espaço: o que compara assuntos e valores.
pub(crate) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
            'ď' | 'đ' => 'd',
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
            'ł' | 'ľ' | 'ĺ' | 'ļ' => 'l',
            'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
            'ŕ' | 'ř' => 'r',
            'ś' | 'ŝ' | 'ş' | 'š' => 's',
            'ţ' | 'ť' => 't',
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            c => c,
        };
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim_end().to_owned()
}

/// `destino + arquivo + assunto` normalizados, num hash curto: casa a lacuna entre análises.
pub fn fingerprint(target_project: Uuid, path: &str, subject: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(target_project.as_bytes());
    hasher.update([0]);
    hasher.update(normalize_path(path).trim_start_matches('/').as_bytes());
    hasher.update([0]);
    hasher.update(fold(subject).as_bytes());
    hex(&hasher.finalize()[..8])
}

fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

/// Texto curto de fora (tag, SHA) numa linha só.
fn tidy(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_owned()
}

// ---------------------------------------------------------------------------------------------------------
// O PR de origem

/// O que o daemon leu do PR agora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullObservation {
    pub state: PullState,
    pub head_sha: String,
    pub merge_sha: Option<String>,
    /// Release que contém o merge, se já houver.
    pub release_tag: Option<String>,
}

/// O pedido depois da observação e o que gravar no histórico.
#[derive(Debug, Clone, PartialEq)]
pub struct RequestChange {
    pub request: DocRequest,
    /// O head SHA mudou (ou foi visto pela primeira vez): a análise anterior, se houver, ficou para trás.
    pub new_head: bool,
    pub events: Vec<(BotEventKind, String)>,
}

/// O pedido não pede mais trabalho do bot: em produção, ou fechado sem merge (que só volta se o PR for reaberto e
/// alguém reler o PR, como o "atualizar" do usuário).
pub fn is_terminal(state: RequestState) -> bool {
    matches!(state, RequestState::ClosedUnmerged | RequestState::Released)
}

/// Aplica ao pedido o que foi visto no PR. `None` quando nada mudou (evento repetido ou pedido em produção). PR
/// fechado sem merge que aparece aberto (ou mesclado) de novo no GitHub foi reaberto: o pedido volta a `open`.
pub fn observe_pull(request: &DocRequest, seen: &PullObservation) -> Option<RequestChange> {
    if request.state == RequestState::Released {
        return None;
    }
    let mut next = request.clone();
    let mut events = Vec::new();
    let mut new_head = false;

    if request.state == RequestState::ClosedUnmerged {
        if seen.state == PullState::Closed {
            return None;
        }
        next.state = RequestState::Open;
        events.push((BotEventKind::RequestOpened, "PR reaberto: o pedido volta a ser acompanhado.".to_owned()));
    }

    if seen.state == PullState::Closed && next.state == RequestState::Open {
        next.state = RequestState::ClosedUnmerged;
        events.push((BotEventKind::PullClosed, "PR fechado sem merge: as lacunas abertas ficam obsoletas.".to_owned()));
    }

    let head = tidy(&seen.head_sha, 64);
    let same_head = request.head_sha.as_deref().is_some_and(|old| old.eq_ignore_ascii_case(&head));
    if next.state != RequestState::ClosedUnmerged && !head.is_empty() && !same_head {
        if let Some(old) = &request.head_sha {
            events.push((
                BotEventKind::Superseded,
                format!("Novo commit @{}: a análise de @{} fica superada.", short(&head), short(old)),
            ));
        }
        next.head_sha = Some(head);
        new_head = true;
    }

    if seen.state == PullState::Merged {
        let merge_sha = seen.merge_sha.as_deref().map(|sha| tidy(sha, 64)).filter(|sha| !sha.is_empty());
        if next.merge_sha.is_none() {
            next.merge_sha = merge_sha;
        }
        if next.state == RequestState::Open {
            next.state = RequestState::Merged;
            let at = next.merge_sha.as_deref().map(|sha| format!(" @{}", short(sha))).unwrap_or_default();
            events.push((BotEventKind::PullMerged, format!("PR mesclado{at}: aguardando release.")));
        }
    }

    let tag = seen.release_tag.as_deref().map(|tag| tidy(tag, 120)).filter(|tag| !tag.is_empty());
    if next.state == RequestState::Merged
        && let Some(tag) = tag
    {
        events.push((BotEventKind::Released, format!("Em produção: a release {tag} contém o merge.")));
        next.state = RequestState::Released;
        next.release_tag = Some(tag);
    }

    if next == *request {
        return None;
    }
    next.version += 1;
    Some(RequestChange { request: next, new_head, events })
}

// ---------------------------------------------------------------------------------------------------------
// Lacunas

/// O que gravar depois de uma análise: lacunas novas, lacunas alteradas e o histórico.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GapPlan {
    pub created: Vec<Gap>,
    pub updated: Vec<Gap>,
    pub events: Vec<(Option<Uuid>, BotEventKind, String)>,
}

/// O fato com esse assunto.
fn fact_of<'a>(facts: &'a [Fact], subject: &str) -> Option<&'a Fact> {
    let key = fold(subject);
    facts.iter().find(|fact| fold(&fact.subject) == key)
}

/// O mesmo valor dito de outro jeito: igual sem caixa, acento e pontuação, ou o mesmo literal de tempo, tamanho ou
/// número (`60 minutos` e `1 hora`, `3600` e `1h`, `1 GiB` e `1024 MiB`).
pub fn same_value(a: &str, b: &str) -> bool {
    if fold(a) == fold(b) {
        return true;
    }
    let forms = |text: &str| -> HashSet<String> {
        super::evidence::unit_variants(text).into_iter().map(|form| fold(&form)).collect()
    };
    let (a_forms, b_forms) = (forms(a), forms(b));
    // Só um literal que vira quantidade tem variantes além de si mesmo.
    a_forms.len() > 1 && b_forms.len() > 1 && !a_forms.is_disjoint(&b_forms)
}

/// Lacuna já em edição cujo fato exigido mudou: `stale`, com a nota. A tarefa não é tocada. Só conta a mudança de
/// verdade: o fato novo precisa ter evidência conferida na origem e o valor precisa ser outro, não o mesmo dito de
/// outro jeito ([`same_value`]).
fn mark_stale(gap: &mut Gap, before: &[Fact], now: &[Fact], head: &str) {
    if !matches!(gap.state, GapState::Preparing | GapState::Ready | GapState::Published) {
        return;
    }
    let (Some(old), Some(fact)) = (fact_of(before, &gap.subject).and_then(|f| f.after.as_deref()), fact_of(now, &gap.subject))
    else {
        return;
    };
    let Some(new) = fact.after.as_deref() else { return };
    if fact.evidence.is_empty() || same_value(old, new) {
        return;
    }
    gap.state = GapState::Stale;
    gap.note = Some(format!(
        "Com o commit @{}, o fato mudou de «{old}» para «{new}». A edição em andamento não foi alterada: reaplique \
         ou descarte.",
        short(head)
    ));
}

fn push_update(plan: &mut GapPlan, before: &Gap, mut next: Gap, now: DateTime<Utc>) {
    if next == *before {
        return;
    }
    if next.state != before.state {
        let text = match next.state {
            GapState::Stale => format!("Lacuna desatualizada em {}: o fato exigido mudou.", next.path),
            GapState::Done => format!("Lacuna resolvida: a citação não está mais em {}.", next.path),
            state => format!("Lacuna em {}: {:?} -> {state:?}.", next.path, before.state),
        };
        plan.events.push((Some(next.id), BotEventKind::GapChanged, text));
    }
    next.updated_at = now;
    plan.updated.push(next);
}

/// Junta as lacunas de uma análise concluída com as que o pedido já tem.
///
/// - achado que casa com lacuna pendente (fingerprint ou mesma citação): atualiza citação, porquê, proposta,
///   `last_analysis` e `last_sha`; se o `after` do fato mudou e a lacuna está em edição, `stale`;
/// - achado que casa com lacuna já decidida (feita, ignorada, obsoleta, órfã): nada;
/// - achado novo: lacuna `open` com a cópia do vínculo `source_project -> destino` (sem vínculo, o achado fica fora);
/// - lacuna aberta (ou em conflito) que a análise não reapontou: `done` se `quote_still_there` diz `Some(false)`;
///   senão fica; em edição, só confere o `after` do fato;
/// - destino não consultado nesta análise: as lacunas dele ficam intactas.
#[allow(clippy::too_many_arguments)]
pub fn merge_gaps(
    request: &DocRequest,
    analysis: &Analysis,
    report: &Report,
    existing: &[Gap],
    links: &[BotLink],
    facts_before: &[Fact],
    quote_still_there: &dyn Fn(&Gap) -> Option<bool>,
    now: DateTime<Utc>,
) -> GapPlan {
    let mut plan = GapPlan::default();
    let consulted: HashSet<Uuid> = analysis
        .targets
        .iter()
        .filter(|t| t.sha.is_some() && t.state != CoverageState::Unreachable)
        .map(|t| t.project_id)
        .collect();
    let mut touched: HashSet<Uuid> = HashSet::new();
    let mut fingerprints = HashSet::new();

    for finding in &report.gaps {
        let citation = &finding.citation;
        let project = citation.project_id;
        if !consulted.contains(&project) {
            continue;
        }
        let fp = fingerprint(project, &citation.path, &finding.subject);
        if !fingerprints.insert(fp.clone()) {
            continue;
        }
        let path = normalize_path(&citation.path);
        let quote = squash(&citation.quote);
        let free = |gap: &&Gap| !touched.contains(&gap.id);
        let matched = existing
            .iter()
            .filter(free)
            .find(|g| g.fingerprint == fp && g.state.is_pending())
            .or_else(|| {
                existing.iter().filter(free).find(|g| {
                    g.state.is_pending()
                        && g.target_project == project
                        && normalize_path(&g.path) == path
                        && squash(&g.quote) == quote
                })
            })
            .or_else(|| existing.iter().filter(free).find(|g| g.fingerprint == fp));
        if let Some(gap) = matched {
            touched.insert(gap.id);
            if !gap.state.is_pending() {
                continue;
            }
            let mut next = gap.clone();
            next.path = path;
            next.start_line = citation.start_line;
            next.end_line = citation.end_line;
            next.quote = citation.quote.clone();
            next.why = finding.why.clone();
            next.proposal = finding.proposal.clone();
            next.derived = finding.derived;
            next.target_sha = citation.sha.clone();
            next.last_analysis = analysis.id;
            next.last_sha = analysis.head_sha.clone();
            mark_stale(&mut next, facts_before, &report.facts, &analysis.head_sha);
            push_update(&mut plan, gap, next, now);
            continue;
        }
        let Some(link) = links.iter().find(|l| l.from_project == request.source_project && l.to_project == project) else {
            continue;
        };
        let gap = Gap {
            id: Uuid::new_v4(),
            request_id: request.id,
            bot_id: request.bot_id,
            link: link.clone(),
            target_project: project,
            path,
            start_line: citation.start_line,
            end_line: citation.end_line,
            quote: citation.quote.clone(),
            subject: finding.subject.clone(),
            fingerprint: fp,
            why: finding.why.clone(),
            proposal: finding.proposal.clone(),
            derived: finding.derived,
            state: GapState::Open,
            first_analysis: analysis.id,
            last_analysis: analysis.id,
            last_sha: analysis.head_sha.clone(),
            target_sha: citation.sha.clone(),
            work_item_id: None,
            task_id: None,
            after_gap: None,
            published: None,
            files: Vec::new(),
            prepared: 0,
            note: None,
            feedback: None,
            created_at: now,
            updated_at: now,
            version: 0,
        };
        let lines = if gap.start_line == gap.end_line {
            gap.start_line.to_string()
        } else {
            format!("{}-{}", gap.start_line, gap.end_line)
        };
        plan.events.push((Some(gap.id), BotEventKind::GapOpened, format!("Lacuna em {}:{lines}: {}", gap.path, gap.subject)));
        plan.created.push(gap);
    }

    for gap in existing {
        if touched.contains(&gap.id) || !gap.state.is_pending() || !consulted.contains(&gap.target_project) {
            continue;
        }
        let mut next = gap.clone();
        if matches!(gap.state, GapState::Open | GapState::Conflict) {
            if quote_still_there(gap) == Some(false) {
                next.state = GapState::Done;
                next.note = Some("A citação não está mais no destino.".to_owned());
            }
        } else {
            mark_stale(&mut next, facts_before, &report.facts, &analysis.head_sha);
        }
        push_update(&mut plan, gap, next, now);
    }
    plan
}

const CLOSED_NOTE: &str = "O PR de origem foi fechado sem merge.";
const CLOSED_EDITING_NOTE: &str = "O PR de origem foi fechado sem merge: descarte a edição ou feche o PR do destino.";

/// PR de origem fechado sem merge: as lacunas abertas ficam obsoletas; as em edição ganham uma nota (nada publicado
/// é desfeito sozinho). Devolve só as que mudaram.
pub fn close_unmerged(gaps: &[Gap], now: DateTime<Utc>) -> Vec<Gap> {
    gaps.iter()
        .filter_map(|gap| {
            let mut next = gap.clone();
            match gap.state {
                GapState::Open | GapState::Stale | GapState::Conflict => {
                    next.state = GapState::Obsolete;
                    next.note = Some(CLOSED_NOTE.to_owned());
                }
                GapState::Preparing | GapState::Ready | GapState::Published => next.note = Some(CLOSED_EDITING_NOTE.to_owned()),
                _ => return None,
            }
            (next != *gap).then(|| {
                next.updated_at = now;
                next
            })
        })
        .collect()
}

/// PR de origem reaberto: o que [`close_unmerged`] fez volta (as obsoletas pelo fechamento reabrem; a nota das que
/// estavam em edição sai). Devolve só as que mudaram.
pub fn reopen(gaps: &[Gap], now: DateTime<Utc>) -> Vec<Gap> {
    gaps.iter()
        .filter_map(|gap| {
            let mut next = gap.clone();
            match (gap.state, gap.note.as_deref()) {
                (GapState::Obsolete, Some(CLOSED_NOTE)) => {
                    next.state = GapState::Open;
                    next.note = None;
                }
                (GapState::Preparing | GapState::Ready | GapState::Published, Some(CLOSED_EDITING_NOTE)) => next.note = None,
                _ => return None,
            }
            next.updated_at = now;
            Some(next)
        })
        .collect()
}

/// Lacunas pendentes cujo destino não tem mais vínculo (o vínculo sumiu ou passou a apontar para outro projeto)
/// ficam órfãs. Devolve só as que mudaram.
pub fn orphan(gaps: &[Gap], links: &[BotLink], now: DateTime<Utc>) -> Vec<Gap> {
    gaps.iter()
        .filter(|gap| gap.state.is_pending())
        .filter(|gap| {
            !links.iter().any(|l| {
                l.to_project == gap.target_project && (l.id == gap.link.id || l.from_project == gap.link.from_project)
            })
        })
        .map(|gap| {
            let mut next = gap.clone();
            next.state = GapState::Orphaned;
            next.note = Some("O vínculo com este destino foi removido ou mudou de projeto.".to_owned());
            next.updated_at = now;
            next
        })
        .collect()
}

/// Outra lacuna pendente na mesma passagem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlap {
    None,
    /// Esperar esta, mais antiga, terminar antes de editar.
    After(Uuid),
    /// Mesmo assunto com valor exigido diferente: o usuário decide.
    Conflict(Uuid),
}

/// Linhas que se cruzam, com folga de 2.
fn lines_cross(a: &Gap, b: &Gap) -> bool {
    a.start_line <= b.end_line.saturating_add(2) && b.start_line <= a.end_line.saturating_add(2)
}

/// Sobreposição com outras lacunas pendentes (de qualquer pedido do bot) no mesmo arquivo do mesmo destino.
/// `facts` dá o `after` exigido por uma lacuna.
pub fn overlap(gap: &Gap, others: &[Gap], facts: &dyn Fn(&Gap) -> Option<String>) -> Overlap {
    let path = normalize_path(&gap.path);
    let near: Vec<&Gap> = others
        .iter()
        .filter(|o| {
            o.id != gap.id
                && o.state.is_pending()
                && o.target_project == gap.target_project
                && normalize_path(&o.path) == path
                && lines_cross(gap, o)
        })
        .collect();
    let subject = fold(&gap.subject);
    if let Some(after) = facts(gap) {
        // O mesmo valor dito de outro jeito (`60 minutos` e `1 hora`) não é conflito: a regra é a de `same_value`.
        let conflict = near
            .iter()
            .find(|o| fold(&o.subject) == subject && facts(o).is_some_and(|other| !same_value(&other, &after)));
        if let Some(other) = conflict {
            return Overlap::Conflict(other.id);
        }
    }
    near.iter()
        .filter(|o| (o.created_at, o.id) < (gap.created_at, gap.id))
        .min_by_key(|o| (o.created_at, o.id))
        .map_or(Overlap::None, |o| Overlap::After(o.id))
}

/// Se a publicação pode seguir sem aviso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishGate {
    Allowed,
    /// O motivo; o usuário pode confirmar mesmo assim.
    Warn(String),
}

/// Pode publicar? `immediately`: sim; `on_source_merge`: com o PR de origem mesclado; `on_source_release`: com a
/// mudança em produção.
pub fn publish_gate(link: &BotLink, request: &DocRequest) -> PublishGate {
    let label = request.pull.label();
    let warn = |text: String| PublishGate::Warn(text);
    match (link.publish, request.state) {
        (PublishWhen::Immediately, _) => PublishGate::Allowed,
        (_, RequestState::ClosedUnmerged) => {
            warn(format!("O PR de origem ({label}) foi fechado sem merge: a mudança não vai para o produto."))
        }
        (PublishWhen::OnSourceMerge, RequestState::Merged | RequestState::Released) => PublishGate::Allowed,
        (PublishWhen::OnSourceMerge, RequestState::Open) => warn(format!(
            "O PR de origem ({label}) ainda não foi mesclado: a documentação vai prometer o que o produto ainda não faz."
        )),
        (PublishWhen::OnSourceRelease, RequestState::Released) => PublishGate::Allowed,
        (PublishWhen::OnSourceRelease, RequestState::Merged) => warn(format!(
            "A mudança de {label} foi mesclada, mas ainda não está em produção (nenhuma release a contém)."
        )),
        (PublishWhen::OnSourceRelease, RequestState::Open) => {
            warn(format!("A mudança de {label} ainda não foi mesclada nem está em produção."))
        }
    }
}

/// O vínculo que vale para uma lacuna: o atual do bot (o mesmo id ou, se foi recriado, o mesmo par origem ->
/// destino), combinado com a cópia guardada na lacuna pelo mais restritivo (edição, teto e quando publicar). Os
/// padrões de leitura são os do atual; quem publica confere também os da cópia. `None`: o vínculo foi removido.
pub fn effective_link(gap: &Gap, links: &[BotLink]) -> Option<BotLink> {
    let current = links
        .iter()
        .find(|l| l.id == gap.link.id && l.to_project == gap.target_project)
        .or_else(|| links.iter().find(|l| l.from_project == gap.link.from_project && l.to_project == gap.target_project))?;
    Some(BotLink {
        edit: current.edit.min(gap.link.edit),
        ceiling: current.ceiling.min(gap.link.ceiling),
        publish: current.publish.strictest(gap.link.publish),
        ..current.clone()
    })
}

/// Depois de um dia mesclado sem release, a vigia procura a release no máximo a cada [`RELEASE_BACKOFF_HOURS`].
pub const FRESH_MERGE_HOURS: i64 = 24;
pub const RELEASE_BACKOFF_HOURS: i64 = 6;

/// A lacuna espera algo que só se vê relendo: a edição em andamento ou o PR aberto no destino (também o de uma
/// lacuna que ficou desatualizada depois de publicada).
pub fn tracked(gap: &Gap) -> bool {
    match gap.state {
        GapState::Preparing | GapState::Published => true,
        GapState::Stale => gap.published.as_ref().is_some_and(|p| p.state == PublishedState::Open),
        _ => false,
    }
}

/// Vale procurar a release do pedido mesclado agora: alguma lacuna pendente espera a mudança em produção e, passado
/// um dia do merge, a última procura (`checked_at`) tem mais de [`RELEASE_BACKOFF_HOURS`].
pub fn release_due(
    request: &DocRequest,
    gaps: &[Gap],
    merged_at: DateTime<Utc>,
    checked_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> bool {
    request.state == RequestState::Merged
        && gaps.iter().any(|g| g.state.is_pending() && g.link.publish == PublishWhen::OnSourceRelease)
        && (now - merged_at < chrono::Duration::hours(FRESH_MERGE_HOURS)
            || checked_at.is_none_or(|at| now - at >= chrono::Duration::hours(RELEASE_BACKOFF_HOURS)))
}

/// A vigia tem o que reler neste pedido: o PR ainda aberto, uma lacuna acompanhada ([`tracked`]) ou a release que
/// alguma lacuna espera ([`release_due`]). Pedido mesclado sem nada disso, em produção ou fechado fica parado (o
/// usuário ainda pode pedir para atualizar).
pub fn watch_due(
    request: &DocRequest,
    gaps: &[Gap],
    merged_at: DateTime<Utc>,
    checked_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> bool {
    request.state == RequestState::Open || gaps.iter().any(tracked) || release_due(request, gaps, merged_at, checked_at, now)
}

/// "Feito": a citação antiga (com os espaços normalizados) não está mais no arquivo do branch padrão do destino.
/// Arquivo que não existe mais conta como feito; citação vazia, nunca.
pub fn quote_gone(gap: &Gap, current: Option<&[String]>) -> bool {
    let Some(lines) = current else {
        return true;
    };
    let quote = squash(&gap.quote);
    if quote.is_empty() {
        return false;
    }
    !squash(&lines.join("\n")).contains(&quote)
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::super::{AnalysisStatus, Citation, GapFinding, LinkEdit, PublishedPull, PullRef, TargetCoverage, Verdict};
    use super::*;
    use crate::model::Autonomy;

    const OLD: &str = "9f3c2a1000000000000000000000000000000000";
    const NEW: &str = "c41d9e0000000000000000000000000000000000";
    const DOCS_SHA: &str = "a17e0c4000000000000000000000000000000000";

    fn t0() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z").unwrap().with_timezone(&Utc)
    }

    fn request(source: Uuid) -> DocRequest {
        DocRequest {
            id: Uuid::new_v4(),
            bot_id: Uuid::new_v4(),
            pull: PullRef { owner: "acme".into(), repo: "api".into(), number: 42 },
            title: "TTL".into(),
            source_project: source,
            state: RequestState::Open,
            head_sha: Some(OLD.into()),
            merge_sha: None,
            release_tag: None,
            verdict: None,
            created_at: t0(),
            updated_at: t0(),
            version: 3,
        }
    }

    fn seen(state: PullState, head: &str) -> PullObservation {
        PullObservation { state, head_sha: head.into(), merge_sha: None, release_tag: None }
    }

    fn link(from: Uuid, to: Uuid, publish: PublishWhen) -> BotLink {
        BotLink {
            id: Uuid::new_v4(),
            name: String::new(),
            from_project: from,
            to_project: to,
            role: "portal".into(),
            read: vec![],
            surface: vec![],
            edit: LinkEdit::Propose,
            ceiling: Autonomy::Edit,
            publish,
            instructions: String::new(),
        }
    }

    fn gap(request: &DocRequest, link: &BotLink, path: &str, lines: (u32, u32), subject: &str, quote: &str) -> Gap {
        Gap {
            id: Uuid::new_v4(),
            request_id: request.id,
            bot_id: request.bot_id,
            link: link.clone(),
            target_project: link.to_project,
            path: path.into(),
            start_line: lines.0,
            end_line: lines.1,
            quote: quote.into(),
            subject: subject.into(),
            fingerprint: fingerprint(link.to_project, path, subject),
            why: "antigo".into(),
            proposal: "antiga".into(),
            derived: false,
            state: GapState::Open,
            first_analysis: Uuid::new_v4(),
            last_analysis: Uuid::new_v4(),
            last_sha: OLD.into(),
            target_sha: DOCS_SHA.into(),
            work_item_id: None,
            task_id: None,
            after_gap: None,
            published: None,
            files: Vec::new(),
            prepared: 0,
            note: None,
            feedback: None,
            created_at: t0(),
            updated_at: t0(),
            version: 1,
        }
    }

    fn target(project_id: Uuid, state: CoverageState) -> TargetCoverage {
        TargetCoverage {
            project_id,
            name: "x".into(),
            role: String::new(),
            sha: (state != CoverageState::Unreachable).then(|| DOCS_SHA.into()),
            files: 1,
            truncated: false,
            remote_sha: None,
            state,
            error: None,
        }
    }

    fn analysis(request: &DocRequest, targets: Vec<TargetCoverage>) -> Analysis {
        Analysis {
            id: Uuid::new_v4(),
            request_id: request.id,
            bot_id: request.bot_id,
            head_sha: NEW.into(),
            base_sha: None,
            generation: 0,
            status: AnalysisStatus::Done,
            targets,
            report: None,
            rejected: vec![],
            error: None,
            agent: None,
            model: None,
            cost_usd: None,
            cost_estimated: false,
            started_at: t0(),
            finished_at: None,
            superseded_by: None,
        }
    }

    /// Um fato com a evidência conferida na origem.
    fn fact(after: &str) -> Fact {
        let evidence = Citation {
            project_id: Uuid::nil(),
            sha: NEW.into(),
            path: "src/auth/token.rs".into(),
            start_line: 4,
            end_line: 4,
            quote: "pub const ACCESS_TOKEN_TTL: Duration = Duration::from_secs(3600);".into(),
        };
        Fact { subject: "Validade do access token".into(), before: Some("24 h".into()), after: Some(after.into()), evidence: vec![evidence] }
    }

    fn finding(project: Uuid, path: &str, lines: (u32, u32), subject: &str, quote: &str) -> GapFinding {
        GapFinding {
            subject: subject.into(),
            citation: Citation {
                project_id: project,
                sha: DOCS_SHA.into(),
                path: path.into(),
                start_line: lines.0,
                end_line: lines.1,
                quote: quote.into(),
            },
            why: "novo porquê".into(),
            proposal: "nova proposta".into(),
            derived: false,
        }
    }

    fn report(facts: Vec<Fact>, gaps: Vec<GapFinding>) -> Report {
        Report {
            verdict: Verdict::NeedsUpdate,
            summary: String::new(),
            facts,
            gaps,
            covered: vec![],
            no_impact_reason: None,
            missing: vec![],
        }
    }

    const QUOTE: &str = "O access token é válido por 24 horas.";
    const SUBJECT: &str = "Validade do access token";

    #[test]
    fn fingerprint_ignora_caixa_acentos_e_espacos() {
        let id = Uuid::new_v4();
        let a = fingerprint(id, "content/auth/tokens.md", "Validade do access token");
        assert_eq!(a, fingerprint(id, "./content/auth/tokens.md", "  VALIDADE   do access-token "));
        assert_eq!(a, fingerprint(id, "content/auth/tokens.md", "validadé do access token"));
        assert_ne!(a, fingerprint(id, "content/auth/other.md", "Validade do access token"));
        assert_ne!(a, fingerprint(Uuid::new_v4(), "content/auth/tokens.md", "Validade do access token"));
        assert_eq!(a.len(), 16);
    }

    #[test]
    fn mesmo_sha_nao_muda_nada() {
        let r = request(Uuid::new_v4());
        assert_eq!(observe_pull(&r, &seen(PullState::Open, OLD)), None);
        assert_eq!(observe_pull(&r, &seen(PullState::Open, &OLD.to_uppercase())), None);
    }

    #[test]
    fn sha_novo_marca_new_head() {
        let r = request(Uuid::new_v4());
        let change = observe_pull(&r, &seen(PullState::Open, NEW)).unwrap();
        assert!(change.new_head);
        assert_eq!(change.request.head_sha.as_deref(), Some(NEW));
        assert_eq!(change.request.version, r.version + 1);
        assert_eq!(change.events.len(), 1);
        assert_eq!(change.events[0].0, BotEventKind::Superseded);
        assert!(change.events[0].1.contains("@c41d9e0") && change.events[0].1.contains("@9f3c2a1"));

        // Primeira vez que o SHA é visto: new_head, sem evento de commit novo.
        let first = DocRequest { head_sha: None, ..r };
        let change = observe_pull(&first, &seen(PullState::Open, OLD)).unwrap();
        assert!(change.new_head);
        assert!(change.events.is_empty());
    }

    #[test]
    fn fechado_sem_merge_e_terminal() {
        let r = request(Uuid::new_v4());
        let change = observe_pull(&r, &seen(PullState::Closed, NEW)).unwrap();
        assert_eq!(change.request.state, RequestState::ClosedUnmerged);
        assert!(!change.new_head);
        assert_eq!(change.request.head_sha.as_deref(), Some(OLD));
        assert_eq!(change.events[0].0, BotEventKind::PullClosed);
        // Continua fechado: nada muda.
        assert_eq!(observe_pull(&change.request, &seen(PullState::Closed, NEW)), None);
    }

    #[test]
    fn pr_reaberto_volta_a_ser_acompanhado() {
        let closed = DocRequest { state: RequestState::ClosedUnmerged, ..request(Uuid::new_v4()) };
        let change = observe_pull(&closed, &seen(PullState::Open, NEW)).unwrap();
        assert_eq!(change.request.state, RequestState::Open);
        assert!(change.new_head, "o commit novo do PR reaberto também conta");
        assert_eq!(change.request.head_sha.as_deref(), Some(NEW));
        assert_eq!(change.events[0].0, BotEventKind::RequestOpened);
        assert!(change.events[0].1.contains("reaberto"));
        // Reaberto e mesclado entre duas leituras: mesclado.
        let merged = observe_pull(&closed, &PullObservation { merge_sha: Some("m3rge00".into()), ..seen(PullState::Merged, OLD) }).unwrap();
        assert_eq!(merged.request.state, RequestState::Merged);
        assert_eq!(merged.events.iter().map(|e| e.0).collect::<Vec<_>>(), [BotEventKind::RequestOpened, BotEventKind::PullMerged]);
        // Em produção não volta.
        let released = DocRequest { state: RequestState::Released, ..request(Uuid::new_v4()) };
        assert_eq!(observe_pull(&released, &seen(PullState::Open, NEW)), None);

        // As lacunas que o fechamento deixou obsoletas reabrem; a nota das em edição sai; as outras ficam.
        let s = scene();
        let gaps: Vec<Gap> = [GapState::Open, GapState::Preparing, GapState::Ignored]
            .into_iter()
            .map(|state| Gap { state, ..gap(&s.request, &s.links[0], "a.md", (1, 1), SUBJECT, QUOTE) })
            .collect();
        let closed_gaps: Vec<Gap> = close_unmerged(&gaps, t0());
        let mut all = closed_gaps.clone();
        all.push(gaps[2].clone());
        let obsolete_by_hand = Gap { state: GapState::Obsolete, note: Some("outro motivo".into()), ..gaps[0].clone() };
        all.push(obsolete_by_hand);
        let back = reopen(&all, t0() + Duration::hours(1));
        assert_eq!(back.len(), 2);
        assert_eq!((back[0].state, back[0].note.as_deref()), (GapState::Open, None));
        assert_eq!((back[1].state, back[1].note.as_deref()), (GapState::Preparing, None));
    }

    #[test]
    fn mesclado_e_depois_em_producao() {
        let r = request(Uuid::new_v4());
        let merged = PullObservation { merge_sha: Some("m3rge00".into()), ..seen(PullState::Merged, OLD) };
        let change = observe_pull(&r, &merged).unwrap();
        assert_eq!(change.request.state, RequestState::Merged);
        assert_eq!(change.request.merge_sha.as_deref(), Some("m3rge00"));
        assert_eq!(change.events[0].0, BotEventKind::PullMerged);
        assert!(!change.new_head);
        // Repetido: nada.
        assert_eq!(observe_pull(&change.request, &merged), None);

        let released = PullObservation { release_tag: Some("v2.3.0".into()), ..merged.clone() };
        let done = observe_pull(&change.request, &released).unwrap();
        assert_eq!(done.request.state, RequestState::Released);
        assert_eq!(done.request.release_tag.as_deref(), Some("v2.3.0"));
        assert_eq!(done.request.version, change.request.version + 1);
        assert_eq!(done.events[0].0, BotEventKind::Released);
        assert_eq!(observe_pull(&done.request, &released), None, "em produção é terminal");

        // Mesclado e lançado de uma vez: dois eventos.
        let both = observe_pull(&r, &released).unwrap();
        assert_eq!(both.request.state, RequestState::Released);
        assert_eq!(both.events.iter().map(|e| e.0).collect::<Vec<_>>(), [BotEventKind::PullMerged, BotEventKind::Released]);

        // Release sem merge não conta.
        let open = PullObservation { release_tag: Some("v9".into()), ..seen(PullState::Open, OLD) };
        assert_eq!(observe_pull(&r, &open), None);
    }

    struct Scene {
        request: DocRequest,
        docs: Uuid,
        sdk: Uuid,
        links: Vec<BotLink>,
    }

    fn scene() -> Scene {
        let (api, docs, sdk) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let request = request(api);
        let links = vec![link(api, docs, PublishWhen::OnSourceRelease), link(api, sdk, PublishWhen::OnSourceRelease)];
        Scene { request, docs, sdk, links }
    }

    fn there(answer: Option<bool>) -> impl Fn(&Gap) -> Option<bool> {
        move |_| answer
    }

    #[test]
    fn lacuna_reapontada_e_atualizada() {
        let s = scene();
        let old = gap(&s.request, &s.links[0], "content/auth/tokens.md", (41, 43), SUBJECT, QUOTE);
        let a = analysis(&s.request, vec![target(s.docs, CoverageState::NeedsUpdate)]);
        let r = report(vec![fact("1 h")], vec![finding(s.docs, "content/auth/tokens.md", (42, 42), "VALIDADE do access token", QUOTE)]);
        let plan = merge_gaps(&s.request, &a, &r, std::slice::from_ref(&old), &s.links, &[fact("1 h")], &there(Some(true)), t0() + Duration::hours(1));
        assert!(plan.created.is_empty());
        assert_eq!(plan.updated.len(), 1);
        let updated = &plan.updated[0];
        assert_eq!(updated.id, old.id);
        assert_eq!((updated.start_line, updated.end_line), (42, 42));
        assert_eq!(updated.last_analysis, a.id);
        assert_eq!(updated.last_sha, NEW);
        assert_eq!(updated.proposal, "nova proposta");
        assert_eq!(updated.state, GapState::Open);
        assert_eq!(updated.first_analysis, old.first_analysis);
        assert_eq!(updated.updated_at, t0() + Duration::hours(1));
        assert!(plan.events.is_empty(), "reconfirmar não enche o histórico");
    }

    #[test]
    fn mesma_citacao_com_outro_assunto_casa_a_lacuna() {
        let s = scene();
        let old = gap(&s.request, &s.links[0], "content/auth/tokens.md", (42, 42), SUBJECT, QUOTE);
        let a = analysis(&s.request, vec![target(s.docs, CoverageState::NeedsUpdate)]);
        let r = report(vec![], vec![finding(s.docs, "content/auth/tokens.md", (42, 42), "Prazo do token", QUOTE)]);
        let plan = merge_gaps(&s.request, &a, &r, std::slice::from_ref(&old), &s.links, &[], &there(None), t0());
        assert!(plan.created.is_empty());
        assert_eq!(plan.updated[0].id, old.id);
        assert_eq!(plan.updated[0].fingerprint, old.fingerprint, "a identidade da lacuna não muda");
    }

    #[test]
    fn achado_novo_cria_lacuna_com_copia_do_vinculo() {
        let s = scene();
        let stranger = Uuid::new_v4();
        let a = analysis(&s.request, vec![target(s.sdk, CoverageState::NeedsUpdate), target(stranger, CoverageState::NeedsUpdate)]);
        let mut derived = finding(s.sdk, "examples/refresh.ts", (12, 14), SUBJECT, "// renove o token a cada 12 horas");
        derived.derived = true;
        let r = report(vec![fact("1 h")], vec![derived, finding(stranger, "x.md", (1, 1), SUBJECT, "sem vínculo nenhum")]);
        let plan = merge_gaps(&s.request, &a, &r, &[], &s.links, &[], &there(None), t0());
        assert_eq!(plan.created.len(), 1, "achado sem vínculo fica de fora");
        let created = &plan.created[0];
        assert_eq!(created.state, GapState::Open);
        assert_eq!(created.link, s.links[1]);
        assert_eq!(created.target_project, s.sdk);
        assert!(created.derived);
        assert_eq!(created.first_analysis, a.id);
        assert_eq!(created.fingerprint, fingerprint(s.sdk, "examples/refresh.ts", SUBJECT));
        assert_eq!(plan.events, [(Some(created.id), BotEventKind::GapOpened, format!("Lacuna em examples/refresh.ts:12-14: {SUBJECT}"))]);
    }

    #[test]
    fn fato_mudou_com_lacuna_em_edicao_vira_stale() {
        let s = scene();
        let mut preparing = gap(&s.request, &s.links[0], "content/auth/tokens.md", (42, 42), SUBJECT, QUOTE);
        preparing.state = GapState::Preparing;
        let open = gap(&s.request, &s.links[1], "examples/refresh.ts", (12, 14), SUBJECT, "// renove o token a cada 12 horas");
        let a = analysis(&s.request, vec![target(s.docs, CoverageState::NeedsUpdate), target(s.sdk, CoverageState::NeedsUpdate)]);
        let r = report(
            vec![fact("2 h")],
            vec![
                finding(s.docs, "content/auth/tokens.md", (42, 42), SUBJECT, QUOTE),
                finding(s.sdk, "examples/refresh.ts", (12, 14), SUBJECT, "// renove o token a cada 12 horas"),
            ],
        );
        let plan = merge_gaps(&s.request, &a, &r, &[preparing.clone(), open.clone()], &s.links, &[fact("1 h")], &there(Some(true)), t0());
        let docs = plan.updated.iter().find(|g| g.id == preparing.id).unwrap();
        assert_eq!(docs.state, GapState::Stale);
        assert!(docs.note.as_deref().unwrap().contains("«1 h» para «2 h»"));
        let sdk = plan.updated.iter().find(|g| g.id == open.id).unwrap();
        assert_eq!(sdk.state, GapState::Open, "aberta só atualiza a proposta");
        assert_eq!(plan.events.len(), 1);
        assert_eq!(plan.events[0].1, BotEventKind::GapChanged);

        // Em edição e não reapontada: o fato mudou também deixa stale.
        let r = report(vec![fact("2 h")], vec![]);
        let plan = merge_gaps(&s.request, &a, &r, &[preparing.clone()], &s.links, &[fact("1 h")], &there(Some(true)), t0());
        assert_eq!(plan.updated[0].state, GapState::Stale);
    }

    #[test]
    fn mesmo_valor_dito_de_outro_jeito_nao_deixa_stale() {
        assert!(same_value("1 hora", "60 minutos"));
        assert!(same_value("1h", "3600 segundos"));
        assert!(same_value("3600", "1 h"));
        assert!(same_value("Uma Hora.", "uma hora"));
        assert!(!same_value("1 h", "2 h"));
        assert!(!same_value("1 h", "1 dia"));
        assert!(!same_value("renovar sempre", "renovar nunca"));

        let s = scene();
        let mut preparing = gap(&s.request, &s.links[0], "content/auth/tokens.md", (42, 42), SUBJECT, QUOTE);
        preparing.state = GapState::Published;
        let a = analysis(&s.request, vec![target(s.docs, CoverageState::NeedsUpdate)]);
        let found = vec![finding(s.docs, "content/auth/tokens.md", (42, 42), SUBJECT, QUOTE)];
        // "1 hora" vira "60 minutos": o mesmo valor.
        let plan = merge_gaps(&s.request, &a, &report(vec![fact("60 minutos")], found.clone()), std::slice::from_ref(&preparing), &s.links, &[fact("1 hora")], &there(Some(true)), t0());
        assert_eq!(plan.updated[0].state, GapState::Published);
        // Valor novo sem evidência conferida na origem: não conta.
        let unproven = Fact { evidence: vec![], ..fact("2 h") };
        let plan = merge_gaps(&s.request, &a, &report(vec![unproven], found.clone()), std::slice::from_ref(&preparing), &s.links, &[fact("1 h")], &there(Some(true)), t0());
        assert_eq!(plan.updated[0].state, GapState::Published);
        // Valor novo de verdade, provado: stale.
        let plan = merge_gaps(&s.request, &a, &report(vec![fact("2 h")], found), std::slice::from_ref(&preparing), &s.links, &[fact("1 h")], &there(Some(true)), t0());
        assert_eq!(plan.updated[0].state, GapState::Stale);
    }

    #[test]
    fn vinculo_que_vale_e_o_atual_pelo_mais_restritivo() {
        let s = scene();
        let mut copy = s.links[0].clone();
        copy.edit = LinkEdit::Allowed;
        copy.publish = PublishWhen::Immediately;
        let g = gap(&s.request, &copy, "a.md", (1, 1), SUBJECT, QUOTE);
        // O atual desligou a edição e pede a release: vale o atual.
        let current = BotLink { edit: LinkEdit::Off, read: vec!["docs/**".into()], ..s.links[0].clone() };
        let link = effective_link(&g, std::slice::from_ref(&current)).unwrap();
        assert_eq!((link.edit, link.publish, link.read.clone()), (LinkEdit::Off, PublishWhen::OnSourceRelease, vec!["docs/**".to_owned()]));
        // O atual é mais solto que a cópia: vale a cópia.
        let loose = BotLink { edit: LinkEdit::Allowed, ceiling: Autonomy::Edit, publish: PublishWhen::Immediately, ..s.links[0].clone() };
        let strict = gap(&s.request, &BotLink { edit: LinkEdit::Propose, ceiling: Autonomy::ReadOnly, ..s.links[0].clone() }, "a.md", (1, 1), SUBJECT, QUOTE);
        let link = effective_link(&strict, std::slice::from_ref(&loose)).unwrap();
        assert_eq!((link.edit, link.ceiling, link.publish), (LinkEdit::Propose, Autonomy::ReadOnly, PublishWhen::OnSourceRelease));
        // Recriado (outro id) para o mesmo par: acha pelo par. Removido: nenhum.
        let recreated = BotLink { id: Uuid::new_v4(), ..loose };
        assert!(effective_link(&strict, std::slice::from_ref(&recreated)).is_some());
        assert!(effective_link(&strict, &s.links[1..]).is_none());
    }

    #[test]
    fn vigia_para_de_reler_o_que_nao_espera_mais_nada() {
        let s = scene();
        let now = t0() + Duration::days(10);
        let at = |state: RequestState| DocRequest { state, ..s.request.clone() };
        let open_gap = gap(&s.request, &s.links[0], "a.md", (1, 1), SUBJECT, QUOTE);
        let immediately = gap(&s.request, &link(s.request.source_project, s.docs, PublishWhen::Immediately), "a.md", (1, 1), SUBJECT, QUOTE);
        let done = Gap { state: GapState::Done, ..open_gap.clone() };
        let merged_long_ago = t0();
        let merged_now = now - Duration::hours(2);

        assert!(watch_due(&at(RequestState::Open), &[], merged_long_ago, None, now), "PR aberto: sempre");
        for state in [RequestState::Released, RequestState::ClosedUnmerged] {
            assert!(!watch_due(&at(state), std::slice::from_ref(&open_gap), merged_long_ago, None, now));
        }
        // Mesclado: só se alguma lacuna pendente espera a release.
        let merged = at(RequestState::Merged);
        assert!(!watch_due(&merged, &[], merged_long_ago, None, now));
        assert!(!watch_due(&merged, &[done, immediately], merged_long_ago, None, now));
        assert!(watch_due(&merged, std::slice::from_ref(&open_gap), merged_long_ago, None, now));
        // Recém-mesclado: toda passada; depois de um dia, a cada 6 h.
        assert!(watch_due(&merged, std::slice::from_ref(&open_gap), merged_now, Some(now - Duration::minutes(5)), now));
        assert!(!watch_due(&merged, std::slice::from_ref(&open_gap), merged_long_ago, Some(now - Duration::hours(1)), now));
        assert!(watch_due(&merged, std::slice::from_ref(&open_gap), merged_long_ago, Some(now - Duration::hours(7)), now));
        // A edição em andamento ou o PR publicado no destino seguem acompanhados, em qualquer estado.
        let preparing = Gap { state: GapState::Preparing, ..open_gap.clone() };
        assert!(watch_due(&at(RequestState::Released), &[preparing], merged_long_ago, None, now));
        let published = PublishedPull { url: "u".into(), number: 7, branch: "b".into(), state: PublishedState::Open, commit: None };
        let stale = Gap { state: GapState::Stale, published: Some(published.clone()), ..open_gap.clone() };
        assert!(tracked(&stale), "desatualizada depois de publicada segue acompanhada");
        let closed = Gap { published: Some(PublishedPull { state: PublishedState::Closed, ..published }), ..stale };
        assert!(!tracked(&closed));
    }

    #[test]
    fn lacuna_nao_reapontada_so_fecha_se_a_citacao_sumiu() {
        let s = scene();
        let old = gap(&s.request, &s.links[0], "content/auth/tokens.md", (42, 42), SUBJECT, QUOTE);
        let a = analysis(&s.request, vec![target(s.docs, CoverageState::ConsultedSilent)]);
        let r = report(vec![fact("1 h")], vec![]);

        let plan = merge_gaps(&s.request, &a, &r, std::slice::from_ref(&old), &s.links, &[], &there(Some(false)), t0());
        assert_eq!(plan.updated.len(), 1);
        assert_eq!(plan.updated[0].state, GapState::Done);
        assert_eq!(plan.events[0].1, BotEventKind::GapChanged);

        for answer in [Some(true), None] {
            let plan = merge_gaps(&s.request, &a, &r, std::slice::from_ref(&old), &s.links, &[], &there(answer), t0());
            assert_eq!(plan, GapPlan::default(), "variação do modelo não fecha lacuna ({answer:?})");
        }
    }

    #[test]
    fn destino_unreachable_preserva_as_lacunas() {
        let s = scene();
        let old = gap(&s.request, &s.links[0], "content/auth/tokens.md", (42, 42), SUBJECT, QUOTE);
        let a = analysis(&s.request, vec![target(s.docs, CoverageState::Unreachable)]);
        let r = report(vec![fact("1 h")], vec![finding(s.docs, "content/auth/tokens.md", (42, 42), "outro assunto", "outra frase qualquer")]);
        let plan = merge_gaps(&s.request, &a, &r, &[old], &s.links, &[], &there(Some(false)), t0());
        assert_eq!(plan, GapPlan::default());
        // Destino fora da análise também.
        let a = analysis(&s.request, vec![]);
        let old = gap(&s.request, &s.links[0], "content/auth/tokens.md", (42, 42), SUBJECT, QUOTE);
        assert_eq!(merge_gaps(&s.request, &a, &r, &[old], &s.links, &[], &there(Some(false)), t0()), GapPlan::default());
    }

    #[test]
    fn lacuna_decidida_nao_reabre_nem_duplica() {
        let s = scene();
        let mut ignored = gap(&s.request, &s.links[0], "content/auth/tokens.md", (42, 42), SUBJECT, QUOTE);
        ignored.state = GapState::Ignored;
        let a = analysis(&s.request, vec![target(s.docs, CoverageState::NeedsUpdate)]);
        let r = report(vec![], vec![finding(s.docs, "content/auth/tokens.md", (42, 42), SUBJECT, QUOTE)]);
        let plan = merge_gaps(&s.request, &a, &r, &[ignored], &s.links, &[], &there(Some(true)), t0());
        assert_eq!(plan, GapPlan::default());
    }

    #[test]
    fn pr_fechado_sem_merge() {
        let s = scene();
        let mut gaps: Vec<Gap> = [GapState::Open, GapState::Stale, GapState::Conflict, GapState::Preparing, GapState::Published, GapState::Done]
            .into_iter()
            .map(|state| Gap { state, ..gap(&s.request, &s.links[0], "a.md", (1, 1), SUBJECT, QUOTE) })
            .collect();
        let changed = close_unmerged(&gaps, t0() + Duration::minutes(5));
        assert_eq!(changed.len(), 5);
        assert!(changed[..3].iter().all(|g| g.state == GapState::Obsolete));
        assert_eq!(changed[3].state, GapState::Preparing);
        assert_eq!(changed[4].state, GapState::Published);
        assert!(changed[3].note.as_deref().unwrap().contains("descarte a edição"));
        assert!(changed.iter().all(|g| g.updated_at == t0() + Duration::minutes(5)));
        // Já anotadas: nada muda na segunda vez.
        gaps[3].note = Some(CLOSED_EDITING_NOTE.into());
        assert!(close_unmerged(&gaps[3..4], t0()).is_empty());
    }

    #[test]
    fn vinculo_removido_ou_alterado_deixa_orfa() {
        let s = scene();
        let docs_gap = gap(&s.request, &s.links[0], "a.md", (1, 1), SUBJECT, QUOTE);
        let sdk_gap = gap(&s.request, &s.links[1], "b.ts", (1, 1), SUBJECT, QUOTE);
        let mut done = gap(&s.request, &s.links[0], "c.md", (1, 1), SUBJECT, QUOTE);
        done.state = GapState::Done;
        let gaps = [docs_gap.clone(), sdk_gap.clone(), done];

        assert!(orphan(&gaps, &s.links, t0()).is_empty());
        // O vínculo do docs passou a apontar para outro projeto; o do sdk sumiu.
        let moved = BotLink { to_project: Uuid::new_v4(), ..s.links[0].clone() };
        let changed = orphan(&gaps, &[moved], t0());
        assert_eq!(changed.iter().map(|g| g.id).collect::<Vec<_>>(), [docs_gap.id, sdk_gap.id]);
        assert!(changed.iter().all(|g| g.state == GapState::Orphaned));
    }

    #[test]
    fn sobreposicao_espera_a_mais_antiga_ou_vira_conflito() {
        let s = scene();
        let other_request = DocRequest { id: Uuid::new_v4(), ..s.request.clone() };
        let mine = Gap { created_at: t0() + Duration::hours(2), ..gap(&s.request, &s.links[0], "a.md", (40, 42), SUBJECT, QUOTE) };
        let older = Gap { created_at: t0(), ..gap(&other_request, &s.links[0], "a.md", (44, 44), "Limite de requisições", "x") };
        let oldest_far = Gap { created_at: t0() - Duration::hours(1), ..gap(&other_request, &s.links[0], "a.md", (90, 95), SUBJECT, "y") };
        let newer = Gap { created_at: t0() + Duration::hours(3), ..gap(&other_request, &s.links[0], "a.md", (41, 41), "Outro", "z") };
        let mut done = Gap { created_at: t0() - Duration::hours(5), ..gap(&other_request, &s.links[0], "a.md", (41, 41), "Outro", "w") };
        done.state = GapState::Done;
        let others = [older.clone(), oldest_far, newer, done, mine.clone()];
        let after = |g: &Gap| Some(if g.request_id == s.request.id { "1 h" } else { "2 h" }.to_owned());
        assert_eq!(overlap(&mine, &others, &after), Overlap::After(older.id));

        // Mesmo assunto, valor diferente: conflito.
        let rival = Gap { created_at: t0() + Duration::hours(5), ..gap(&other_request, &s.links[0], "a.md", (42, 42), SUBJECT, "v") };
        assert_eq!(overlap(&mine, &[older.clone(), rival.clone()], &after), Overlap::Conflict(rival.id));
        // Mesmo assunto e mesmo valor: só espera.
        let same = |_: &Gap| Some("1 h".to_owned());
        assert_eq!(overlap(&mine, &[older.clone(), rival.clone()], &same), Overlap::After(older.id));
        // O mesmo valor dito de outro jeito também não é conflito.
        let worded = |g: &Gap| Some(if g.request_id == s.request.id { "1 hora" } else { "60 minutos" }.to_owned());
        assert_eq!(overlap(&mine, &[older.clone(), rival], &worded), Overlap::After(older.id));
        // Outro arquivo ou outro destino: nada.
        let elsewhere = Gap { path: "b.md".into(), ..older.clone() };
        let other_target = Gap { target_project: Uuid::new_v4(), ..older };
        assert_eq!(overlap(&mine, &[elsewhere, other_target], &after), Overlap::None);
    }

    #[test]
    fn publicacao_segue_a_politica_do_vinculo() {
        let s = scene();
        let at = |state: RequestState| DocRequest { state, ..s.request.clone() };
        let with = |publish: PublishWhen| BotLink { publish, ..s.links[0].clone() };
        let allowed = |publish, state| publish_gate(&with(publish), &at(state)) == PublishGate::Allowed;

        for state in [RequestState::Open, RequestState::Merged, RequestState::Released, RequestState::ClosedUnmerged] {
            assert!(allowed(PublishWhen::Immediately, state));
        }
        assert!(!allowed(PublishWhen::OnSourceMerge, RequestState::Open));
        assert!(allowed(PublishWhen::OnSourceMerge, RequestState::Merged));
        assert!(allowed(PublishWhen::OnSourceMerge, RequestState::Released));
        assert!(!allowed(PublishWhen::OnSourceRelease, RequestState::Open));
        assert!(!allowed(PublishWhen::OnSourceRelease, RequestState::Merged));
        assert!(allowed(PublishWhen::OnSourceRelease, RequestState::Released));
        match publish_gate(&with(PublishWhen::OnSourceRelease), &at(RequestState::Merged)) {
            PublishGate::Warn(text) => assert!(text.contains("acme/api#42") && text.contains("produção"), "{text}"),
            PublishGate::Allowed => panic!("devia avisar"),
        }
        assert!(matches!(
            publish_gate(&with(PublishWhen::OnSourceMerge), &at(RequestState::ClosedUnmerged)),
            PublishGate::Warn(text) if text.contains("fechado sem merge")
        ));
    }

    #[test]
    fn citacao_sumiu_do_branch_padrao() {
        let s = scene();
        let g = gap(&s.request, &s.links[0], "a.md", (2, 3), SUBJECT, "O access token é\nválido por 24 horas.");
        let lines = |text: &[&str]| text.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>();
        assert!(!quote_gone(&g, Some(&lines(&["# Tokens", "O access token  é", "válido por 24 horas."]))));
        assert!(quote_gone(&g, Some(&lines(&["# Tokens", "O access token é válido por 1 hora."]))));
        assert!(quote_gone(&g, None), "arquivo apagado");
        let empty = Gap { quote: "   ".into(), ..g };
        assert!(!quote_gone(&empty, Some(&[])));
    }
}
