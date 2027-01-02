//! Bots genéricos no `Manager` (regras do bot em `crate::bots`): os vínculos como cadastro próprio, a execução do
//! bot e os gatilhos de PR.
//!
//! - **Vínculos** ([`Manager::save_link`]): projetos que existem, padrões conferidos por `bot_registry::validate_glob`.
//!   Editar vale para todos os bots que usam o vínculo, sem deixar um bot com dois
//!   vínculos do mesmo par origem → destino.
//!   Apagar um vínculo em uso é [`ManagerError::LinkInUse`], com os nomes dos bots.
//! - **Execução** ([`Manager::bot_run`]): uma tarefa comum, enviada por `submit_with` (então `prepare_spec` aplica o
//!   preset e as instruções do projeto), na pasta do projeto pedido, senão o da casa do bot, senão a origem do
//!   primeiro vínculo. As instruções levam o bloco do bot (`bots::bot_block`: missão, vínculos e o PR que
//!   disparou, se houver), e a tarefa leva `meta` `bot.id`, `bot.name`, `bot.source` (e `schedule.id`/`schedule.name`, `bot.pull`)
//!   e o título `"{bot}: {primeira linha do pedido}"` (no disparo por PR, `"{bot}: {evento} {dono/repo#n}"`, sem o
//!   texto do PR). Sem ninguém olhando (`RunSource::unattended`), a autonomia é a menor entre a do preset, o
//!   `ceiling` de cada vínculo e o teto do projeto onde roda; o bot pausado
//!   recusa, e o pedido manual vale mesmo pausado. O título do PR vai no pedido só cercado como dado não confiável
//!   (`events::expand`). `client_ref` torna o envio
//!   idempotente. O pedido aceita `{{bot.name}}` e `{{project.name}}`.
//! - **Execuções** ([`Manager::bot_runs`]) são as tarefas com `meta` `bot.id`.
//! - **Gatilhos de PR** ([`Manager::bot_watch_pulls`], chamado pela vigia do daemon a cada volta): para o bot não
//!   pausado com gatilho ligado, lista pelo provedor os PRs abertos (e os mesclados, se algum gatilho é
//!   `pull_merged`) de cada repositório de origem dos vínculos e decide por `bots::events::plan`. A ação roda
//!   antes de lembrar o PR (a repetição usa o mesmo client_ref:
//!   `bot:{bot}:{gatilho}:{número}:{sha}`); a ação que falha fica lembrada, com o
//!   evento `trigger_failed`, e não insiste. Gatilho desligado, apagado, com outro evento ou bot pausado esquece o
//!   que viu já no `save_bot`, e o repositório que saiu dos vínculos é esquecido na volta seguinte: ligar de novo
//!   (ou devolver o vínculo) recomeça pela primeira volta, que só registra.
//! - **CI de um PR** (`checks_failed`, `checks_passed`, ADR 0107): na mesma volta, consulta os checks só dos PRs em que eles ainda podem
//!   disparar o gatilho (`events::checks_due`), uma vez para todos os gatilhos do bot no repositório. Na primeira consulta que falha, os outros
//!   ficam para a volta seguinte. Um login que não pode ler os checks é dito uma vez no histórico, e não a cada volta.
//! - **Tarefa que falhou** ([`Manager::bot_task_failed`], chamado pelo daemon quando vê no barramento uma tarefa passar
//!   para `failed`) e **item novo** ([`Manager::bot_work_board`], chamado pela vigia dos work items a cada leitura de
//!   um board): para o bot não pausado que alcança o projeto (`Bot::reaches`), cada gatilho ligado do evento abre uma
//!   execução (`run`) no projeto da tarefa ou do item (no do item, a casa se ela estiver entre os projetos do board),
//!   uma vez por cadeia de reenvios ou item pelo `client_ref` (`events::task_ref` com a raiz de `retry_of`,
//!   `events::item_ref`): o que já tem execução não dispara nem grava evento de novo. A tarefa de bot, a subtarefa e a
//!   que ainda vai ser reenviada sozinha não disparam (`events::task_can_trigger`). Item só dispara se o gatilho
//!   nunca o viu naquele board e ele foi criado depois da primeira leitura (`events::new_items`, tabela
//!   `bot_item_seen`, esquecida no `save_bot` como a dos PRs): item antigo que volta à janela da lista não conta.
//!   A execução leva `meta`
//!   `bot.task` ou `bot.item_provider`/`bot.item_id`/`bot.item_url`, e o título `"{bot}: tarefa que falhou {id}"` ou
//!   `"{bot}: item novo {provedor} #{id}"`, sem o texto de terceiros.
//! - **Evento de plugin** ([`Manager::bot_plugin_event`], chamado pelo hospedeiro quando um plugin pede `triggers/fire`): para o
//!   bot não pausado com um gatilho daquele plugin e evento. Uma vez por `key` (`events::plugin_ref`), com `meta` `bot.plugin`,
//!   `bot.plugin_event` e `bot.plugin_url`. O texto do plugin vai só no bloco de dados (`events::plugin_data`).
//! - **Ação `workflow`** ([`Manager::bot_trigger_run`]): no lugar da tarefa, o evento roda um workflow da biblioteca com as entradas do
//!   gatilho. O bot dá o projeto e o teto de acesso (o mesmo da execução sem ninguém olhando); a missão e os vínculos não vão. O
//!   texto de terceiros entra na entrada só como dado (`events::fill`).
//! - **Teto por hora** (`Limits::bot_runs_per_hour`, `AV_BOT_RUNS_PER_HOUR`): toda execução por evento (PR, tarefa,
//!   item) passa por `bot_event_run`, que, sob `claims` do bot, conta as execuções por evento da última hora. Acima do
//!   teto nada abre e o histórico ganha `trigger_failed` com o motivo; o PR não fica lembrado (a volta seguinte tenta de
//!   novo), a tarefa e o item ficam só no histórico. O `client_ref` que já tem tarefa devolve a dela, sem contar.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::Utc;
use uuid::Uuid;

use super::bot_registry::{
    MAX_LINK_INSTRUCTIONS, MAX_ROLE, clip, event, pulls_of, globs, invalid,
};
use super::workflows::{Opened, WorkflowOrigin, WorkflowRequest, run_id_of};
use super::{Manager, ManagerError, Result, SubmitOptions};
use crate::bots::events::{self, ListedPull, PullFire, Seen, SeenState, TriggerFire};
use crate::bots::{
    BOT_BLOCK_END, BOT_BLOCK_START, Bot, BotEventKind, BotLink, BotLinkInput, BotRef, BotRunInput, BotSummary,
    BotTrigger, LinkEdit, LinkSummary, MAX_RECENT_RUNS, PullRef, RecentRun, RunSource, TriggerAction, TriggerEvent,
};
use crate::providers::Capability;
use crate::providers::pulls::{self, RepoId};
use crate::model::{Autonomy, BusMessage, MessageOrigin, MessagePart, Project, PullChecks, Task, TaskFilter, TaskSpec, WorkItemRef};
use crate::store::bots::{self as db, SeenRow};
use crate::store::{WorkflowRunFilter, off_runtime};
use crate::workflows::WorkflowRun;
use crate::integrations::WorkItem;
use crate::work_watch::WorkItemChange;

/// Nome de um vínculo, em caracteres.
const MAX_LINK_NAME: usize = 60;
/// O pedido de uma execução, em bytes.
const MAX_RUN_PROMPT: usize = 32_768;
/// Execuções numa consulta.
const MAX_RUNS: usize = 200;
/// Execuções do bot lidas para contar o teto por hora.
const EVENT_RUNS_SCAN: usize = 2000;
/// O pedido quando só a missão basta.
const MISSION_ONLY: &str = "Cumpra a missão descrita nas instruções.";

fn event_text(event: TriggerEvent) -> &'static str {
    match event {
        TriggerEvent::PullOpened => "PR aberto",
        TriggerEvent::PullUpdated => "commit novo no PR",
        TriggerEvent::PullMerged => "PR mesclado",
        TriggerEvent::ChecksFailed => "CI do PR falhou",
        TriggerEvent::ChecksPassed => "CI do PR passou",
        TriggerEvent::TaskFailed => "tarefa que falhou",
        TriggerEvent::WorkItemAdded => "item novo",
        TriggerEvent::PluginEvent => "evento de plugin",
    }
}

/// O que disparou uma execução fora de um PR (o PR vai em `BotRunInput::pull`).
#[derive(Clone, Copy)]
enum Origin<'a> {
    /// A tarefa que falhou e o nome do projeto dela.
    Task(&'a Task, &'a str),
    Item(&'a WorkItemChange),
    Plugin(&'a events::PluginEvent),
}

/// Os checks dos PRs de um repositório, lidos numa volta da vigia.
#[derive(Default)]
struct SeenChecks {
    found: HashMap<u32, PullChecks>,
    /// Uma leitura falhou: as outras ficam para a volta seguinte.
    failed: bool,
}

/// Por que uma execução por evento não abriu.
enum EventRunError {
    /// O teto por hora do bot (`Limits::bot_runs_per_hour`), com o motivo.
    Capped(String),
    Failed(ManagerError),
}

impl EventRunError {
    fn into_manager(self) -> ManagerError {
        match self {
            Self::Capped(reason) => invalid(reason),
            Self::Failed(e) => e,
        }
    }
}

impl std::fmt::Display for EventRunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Capped(reason) => f.write_str(reason),
            Self::Failed(e) => e.fmt(f),
        }
    }
}

/// Os 8 primeiros caracteres de um id, para a tela.
fn short(id: Uuid) -> String {
    id.to_string()[..8].to_owned()
}

/// O que o gatilho abriu, para o histórico do bot.
fn opened_text(opened: &Opened) -> String {
    match opened {
        Opened::Task(task) => format!("execução {} aberta", short(task.id)),
        Opened::Workflow(run) => format!("workflow «{}» começou ({})", run.label(), short(run.id)),
    }
}

fn edit_text(edit: LinkEdit) -> &'static str {
    match edit {
        LinkEdit::Off => "não editar: só apontar o que precisa mudar",
        LinkEdit::Propose => "propor a edição; quem aplica é o usuário",
        LinkEdit::Allowed => "pode editar (publicar continua sendo do usuário)",
    }
}

/// A home do repositório, como [`PullRef::home`].
fn home_of(repo: &RepoId) -> String {
    PullRef::new(repo, 1).home()
}

/// O bloco do bot nas instruções da execução: missão, vínculos e o PR que disparou.
fn bot_block(bot: &Bot, projects: &[Project], source: RunSource, pull: Option<&PullRef>, origin: Option<Origin>) -> String {
    let name_of = |id: Uuid| projects.iter().find(|p| p.id == id);
    let mut out = format!("{BOT_BLOCK_START}\n## Bot {}\n\n", bot.name);
    if !bot.description.is_empty() {
        out.push_str(&format!("{}\n\n", bot.description));
    }
    if !bot.instructions.is_empty() {
        out.push_str(&format!("### Missão\n\n{}\n\n", bot.instructions));
    }
    if !bot.links.is_empty() {
        out.push_str("### Projetos vinculados\n\nMudanças em uma origem podem afetar o destino.\n\n");
        for link in &bot.links {
            let (from, to) = (name_of(link.from_project), name_of(link.to_project));
            let to_name = to.map_or_else(|| link.to_project.to_string(), |p| p.name.clone());
            let from_name = from.map_or_else(|| link.from_project.to_string(), |p| p.name.clone());
            let read = (!link.read.is_empty())
                .then(|| link.read.iter().map(|g| format!("`{g}`")).collect::<Vec<_>>().join(", "));
            out.push_str(&format!("- **{to_name}**"));
            if let Some(path) = to.map(|p| p.path.as_str()) {
                out.push_str(&format!(" (`{path}`)"));
            }
            if !link.role.is_empty() {
                out.push_str(&format!(", papel {}", link.role));
            }
            if !link.name.is_empty() {
                out.push_str(&format!(", vínculo «{}»", link.name));
            }
            out.push_str(&format!(
                "; origem: {from_name}{}.{} Edição: {}.\n",
                from.map(|p| format!(" (`{}`)", p.path)).unwrap_or_default(),
                read.map(|read| format!(" No destino, leia só: {read}.")).unwrap_or_default(),
                edit_text(link.edit)
            ));
            if !link.instructions.is_empty() {
                let body: String = link.instructions.lines().map(|line| format!("  {line}\n")).collect();
                out.push_str(&body);
            }
        }
        out.push('\n');
    }
    if let Some(pull) = pull {
        let why = match source {
            RunSource::PullOpened => "um PR aberto",
            RunSource::PullUpdated => "um commit novo no PR",
            RunSource::PullMerged => "o merge do PR",
            RunSource::ChecksFailed => "uma falha no CI do PR",
            RunSource::ChecksPassed => "o CI do PR, que passou",
            _ => "o PR",
        };
        out.push_str(&format!("### Origem desta execução\n\nDisparada por {why}: [{}]({}).\n\n", pull.label(), pull.url()));
    }
    match origin {
        Some(Origin::Task(task, project)) => out.push_str(&format!(
            "### Origem desta execução\n\nDisparada pela falha da tarefa `{}` no projeto {project}. Os dados dela estão no pedido.\n\n",
            task.id
        )),
        Some(Origin::Item(change)) => out.push_str(&format!(
            "### Origem desta execução\n\nDisparada por um item novo ({}). Os dados dele estão no pedido.\n\n",
            events::item_label(change)
        )),
        Some(Origin::Plugin(event)) => out.push_str(&format!(
            "### Origem desta execução\n\nDisparada por um evento de plugin ({}). Os dados dele estão no pedido.\n\n",
            event.label
        )),
        None => {}
    }
    out.push_str(BOT_BLOCK_END);
    out
}

impl Manager {
    // ------------------------------------------------------------------ vínculos

    /// Os vínculos cadastrados, com os bots que usam cada um.
    pub fn links(&self) -> Result<Vec<LinkSummary>> {
        let (links, bots) = self.inner.store.read_bots(|conn| Ok((db::links(conn)?, db::bots(conn)?)))?;
        Ok(links
            .into_iter()
            .map(|link| {
                let bots = bots
                    .iter()
                    .filter(|b| b.link_ids.contains(&link.id))
                    .map(|b| BotRef { id: b.id, name: b.name.clone() })
                    .collect();
                LinkSummary { link, bots }
            })
            .collect())
    }

    pub fn link(&self, id: Uuid) -> Result<BotLink> {
        self.inner.store.read_bots(|conn| db::link(conn, id))?.ok_or(ManagerError::BotNotFound(id))
    }

    /// Cria (`id` vazio) ou altera um vínculo; o `id` de `input` é ignorado. A mudança vale para todos os bots que
    /// usam o vínculo.
    pub fn save_link(&self, id: Option<Uuid>, input: BotLinkInput) -> Result<BotLink> {
        let name = input.name.trim().to_owned();
        if name.chars().count() > MAX_LINK_NAME || name.chars().any(char::is_control) {
            return Err(invalid(format!("o nome de um vínculo tem no máximo {MAX_LINK_NAME} caracteres")));
        }
        let projects: HashSet<Uuid> = self.projects()?.into_iter().map(|p| p.id).collect();
        for project in [input.from_project, input.to_project] {
            if !projects.contains(&project) {
                return Err(ManagerError::ProjectNotFound(project));
            }
        }
        if input.role.trim().chars().count() > MAX_ROLE {
            return Err(invalid(format!("o papel de um vínculo tem no máximo {MAX_ROLE} caracteres")));
        }
        if input.instructions.len() > MAX_LINK_INSTRUCTIONS {
            return Err(invalid(format!("as instruções de um vínculo têm no máximo {MAX_LINK_INSTRUCTIONS} bytes")));
        }
        let read = globs(&input.read, "read")?;
        let saved = self.inner.store.write_bots(|tx| {
            if let Some(id) = id {
                db::link(tx, id)?.ok_or(ManagerError::BotNotFound(id))?;
            }
            let link = BotLink {
                id: id.unwrap_or_else(Uuid::new_v4),
                name: name.clone(),
                from_project: input.from_project,
                to_project: input.to_project,
                role: input.role.trim().to_owned(),
                read: read.clone(),
                edit: input.edit,
                ceiling: input.ceiling,
                instructions: input.instructions.trim().to_owned(),
            };
            let users: Vec<Bot> = db::bots(tx)?.into_iter().filter(|b| b.link_ids.contains(&link.id)).collect();
            for bot in &users {
                let clash = bot.links.iter().any(|l| {
                    l.id != link.id && l.from_project == link.from_project && l.to_project == link.to_project
                });
                if clash {
                    return Err(invalid(format!(
                        "o bot {} já tem outro vínculo da mesma origem para o mesmo destino",
                        bot.name
                    )));
                }
            }
            db::save_link(tx, &link)?;
            Ok(link)
        })?;
        self.publish(BusMessage::BotsChanged);
        Ok(saved)
    }

    /// Apaga um vínculo que nenhum bot usa; em uso, [`ManagerError::LinkInUse`] com os nomes dos bots.
    pub fn delete_link(&self, id: Uuid) -> Result<()> {
        self.inner.store.write_bots(|tx| {
            let users: Vec<String> =
                db::bots(tx)?.into_iter().filter(|b| b.link_ids.contains(&id)).map(|b| b.name).collect();
            if !users.is_empty() {
                return Err(ManagerError::LinkInUse(format!(
                    "o vínculo é usado por {}: tire-o desses bots antes de apagar",
                    users.join(", ")
                )));
            }
            if db::delete_link(tx, id)? { Ok(()) } else { Err(ManagerError::BotNotFound(id)) }
        })?;
        self.publish(BusMessage::BotsChanged);
        Ok(())
    }

    // ---------------------------------------------------------------- execuções

    /// Abre uma tarefa do bot com o pedido: o preset do bot (ou o agent padrão do projeto), a missão e os vínculos
    /// nas instruções, `meta` do bot e título `"{bot}: {pedido}"`. Regras no `//!`.
    pub fn bot_run(&self, bot: Uuid, input: BotRunInput) -> Result<Task> {
        self.bot_event_run(bot, input, None).map_err(EventRunError::into_manager)
    }

    /// A execução, com o teto por hora quando ela vem de um evento (`RunSource::event`): sob a trava do bot, a que já
    /// existe pelo `client_ref` volta como está, e acima de `Limits::bot_runs_per_hour` execuções por evento na última
    /// hora o disparo é [`EventRunError::Capped`] e nada abre. Pedido direto e agenda não contam nem são contados.
    fn bot_event_run(&self, bot: Uuid, input: BotRunInput, origin: Option<Origin>) -> std::result::Result<Task, EventRunError> {
        if input.source.event().is_none() {
            return self.bot_run_from(bot, input, origin).map_err(EventRunError::Failed);
        }
        // A contagem e o envio juntos: disparos em paralelo (o seguidor abre uma task por falha) não furam o teto.
        let _claim = self.inner.claims.lock(bot);
        if let Some(client_ref) = &input.client_ref
            && let Some(task) = self.inner.store.task_by_client_ref(client_ref).map_err(|e| EventRunError::Failed(e.into()))?
        {
            return Ok(task);
        }
        self.check_event_cap(bot)?;
        self.bot_run_from(bot, input, origin).map_err(EventRunError::Failed)
    }

    /// Onde uma execução do bot roda: o projeto pedido, o da conversa que pediu, a casa dele ou a origem do primeiro vínculo.
    fn bot_project(&self, bot: &Bot, asked: Option<Uuid>, parent: Option<Uuid>) -> Result<Uuid> {
        asked
            .or(parent)
            .or(bot.home_project)
            .or_else(|| bot.links.first().map(|l| l.from_project))
            .ok_or_else(|| invalid(format!("o bot {} não tem projeto: escolha um projeto ou defina o projeto da casa", bot.name)))
    }

    /// As execuções do bot abertas por evento (`bot.source` que não é `manual` nem `schedule`) na última hora.
    fn bot_event_runs_last_hour(&self, bot: Uuid) -> Result<usize> {
        let since = Utc::now() - chrono::Duration::hours(1);
        let meta = [("bot.id".to_owned(), bot.to_string())];
        // Das mais novas para as mais antigas: as da última hora vêm primeiro.
        let filter = WorkflowRunFilter { origin: Some(bot), ..WorkflowRunFilter::default() };
        let runs = off_runtime(|| self.inner.store.workflow_runs(&filter))?.iter().filter(|r| r.started_at >= since).count();
        let tasks = self.list_tasks_with_meta(EVENT_RUNS_SCAN, None, &TaskFilter::default(), &meta, None)?;
        Ok(tasks
            .iter()
            .filter(|t| t.created_at >= since)
            .filter(|t| t.meta.get("bot.source").is_some_and(|s| s != RunSource::Manual.as_str() && s != RunSource::Schedule.as_str()))
            .count()
            + runs)
    }

    /// O evento já abriu uma tarefa ou uma execução de workflow.
    fn event_served(&self, client_ref: &str) -> Result<bool> {
        Ok(self.inner.store.task_by_client_ref(client_ref)?.is_some()
            || off_runtime(|| self.inner.store.workflow_run(run_id_of(client_ref)))?.is_some())
    }

    /// A ação de um gatilho: a tarefa do bot ou, na ação `workflow`, a execução dele no mesmo projeto. `fill` troca as variáveis do
    /// evento numa entrada. O teto por hora e o `client_ref` valem para as duas.
    fn bot_trigger_run(&self, bot: &Bot, trigger: &BotTrigger, input: BotRunInput, origin: Option<Origin>, fill: &dyn Fn(&str) -> String) -> std::result::Result<Opened, EventRunError> {
        let Some(call) = trigger.workflow.as_ref().filter(|_| trigger.action == TriggerAction::Workflow) else {
            return self.bot_event_run(bot.id, input, origin).map(|task| Opened::Task(Box::new(task)));
        };
        let _claim = self.inner.claims.lock(bot.id);
        // O teto só entre a conferência do que já existe e o começo da execução nova.
        let started = |cap: bool| -> Result<Option<WorkflowRun>> {
            if let Some(client_ref) = &input.client_ref
                && let Some(run) = off_runtime(|| self.inner.store.workflow_run(run_id_of(client_ref)))?
            {
                return Ok(Some(run));
            }
            if cap {
                return Ok(None);
            }
            let project = self.project(self.bot_project(bot, input.project_id, None)?)?;
            let preset = match bot.preset_id {
                Some(id) => self.presets()?.into_iter().find(|p| p.id == id).map(|p| p.autonomy),
                None => None,
            };
            let ceiling = self.bot_unattended_autonomy(bot, &project, preset.or(project.defaults.autonomy).unwrap_or_default())?;
            let inputs = call.inputs.iter().map(|(id, text)| (id.clone(), fill(text).replace("{{project.name}}", &project.name))).collect();
            let request = WorkflowRequest::new(project.id, &call.name, inputs, WorkflowOrigin::Bot(bot.id, ceiling));
            self.run_workflow(WorkflowRequest { client_ref: input.client_ref.clone(), ..request }).map(Some)
        };
        let capped = self.check_event_cap(bot.id);
        match (started(capped.is_err()).map_err(EventRunError::Failed)?, capped) {
            (Some(run), _) => Ok(Opened::Workflow(Box::new(run))),
            (None, Err(e)) => Err(e),
            (None, Ok(())) => Err(EventRunError::Failed(invalid("o workflow não começou"))),
        }
    }

    /// Recusa a execução por evento acima do teto por hora. Com a trava do bot na mão.
    fn check_event_cap(&self, bot: Uuid) -> std::result::Result<(), EventRunError> {
        let cap = self.limits().bot_runs_per_hour;
        if cap > 0 && self.bot_event_runs_last_hour(bot).map_err(EventRunError::Failed)? >= cap as usize {
            return Err(EventRunError::Capped(format!("teto de {cap} execuções por hora atingido")));
        }
        Ok(())
    }

    /// [`Manager::bot_run`] com o que disparou a execução fora de um PR (tarefa que falhou, item novo).
    fn bot_run_from(&self, bot: Uuid, input: BotRunInput, origin: Option<Origin>) -> Result<Task> {
        let bot = self.bot(bot)?;
        if bot.paused && input.source.unattended() {
            return Err(invalid(format!("o bot {} está pausado: retome-o para ele rodar sozinho", bot.name)));
        }
        if input.prompt.len() > MAX_RUN_PROMPT {
            return Err(invalid(format!("o pedido ao bot tem no máximo {MAX_RUN_PROMPT} bytes")));
        }
        if let Some(pull) = &input.pull {
            super::bot_registry::check_pull(pull)?;
        }
        if (input.context || input.continue_id.is_some()) && input.parent_id.is_none() {
            return Err(invalid("contexto e continuação só valem num pedido feito por uma tarefa (`parent_id`)"));
        }
        if let Some(child) = input.continue_id {
            return self.bot_continue(&bot, &input, child);
        }
        let parent = input.parent_id.map(|id| self.get_task(id)).transpose()?;
        // Pedida por uma conversa, roda no projeto dela quando o bot o alcança: "revise o diff" é o diff dali.
        let parent_project = match &parent {
            Some(parent) => self.project_for(&parent.spec.cwd)?.map(|p| p.id).filter(|id| bot.reaches(*id)),
            None => None,
        };
        let project = self.project(self.bot_project(&bot, input.project_id, parent_project)?)?;
        let preset = match bot.preset_id {
            Some(id) => Some(self.presets()?.into_iter().find(|p| p.id == id).ok_or(ManagerError::PresetNotFound(id))?),
            None => None,
        };
        let prompt = input.prompt.trim().replace("{{bot.name}}", &bot.name).replace("{{project.name}}", &project.name);
        if prompt.is_empty() && input.parts.is_empty() && bot.instructions.is_empty() {
            return Err(invalid(format!("diga o que o bot {} deve fazer: ele não tem missão", bot.name)));
        }
        let mut parts = input.parts.clone();
        if let Some(parent) = parent.as_ref().filter(|_| input.context) {
            parts.extend(self.conversation_part(parent.id)?);
        }
        let mut autonomy =
            preset.as_ref().map(|p| p.autonomy).or(project.defaults.autonomy).unwrap_or_default();
        if input.source.unattended() {
            autonomy = self.bot_unattended_autonomy(&bot, &project, autonomy)?;
        }
        // Pedida por uma tarefa (ou conversa): nunca acima da autonomia dela, a regra do `delegate`. A mãe só leitura
        // deixa a execução só leitura, sem as ferramentas de escrita do agent do bot.
        if let Some(parent) = &parent {
            if parent.status == crate::model::TaskStatus::Cancelled {
                return Err(invalid("a tarefa que pede foi cancelada: o resultado não teria para onde voltar".to_owned()));
            }
            // A do assistente é a exceção: ela só lê no nível perguntar, e o que pede já passou pelo nível ou pelo clique.
            if crate::assistant::reach_of(parent) != Some(crate::assistant::Reach::All) {
                autonomy = autonomy.min(parent.spec.autonomy);
            }
        }
        // Sem escolha do preset ou do projeto: worktree se puder escrever e a pasta for um repositório com commits. A
        // escolha de isolar também só vale onde dá para criar a worktree.
        let isolated = preset.as_ref().map(|p| p.isolated).or(project.defaults.isolated);
        let fallback = isolated != Some(false);
        let projects = self.projects()?;
        let mut related: Vec<WorkItemRef> = input
            .pull
            .iter()
            .map(|pull| WorkItemRef {
                provider: pull.provider.clone(),
                id: pull.number.to_string(),
                title: pull.label(),
                url: pull.url(),
            })
            .collect();
        if let Some(Origin::Item(change)) = origin {
            related.push(WorkItemRef {
                provider: change.provider.clone(),
                id: change.id.clone(),
                title: events::item_label(change),
                url: change.url.clone(),
            });
        }
        let spec = TaskSpec {
            base_branch: None,
            shared_dirs: Vec::new(),
            panels: false,
            agent: self.pick_agent(preset.as_ref(), &project)?,
            prompt: if prompt.is_empty() && input.parts.is_empty() { MISSION_ONLY.to_owned() } else { prompt.clone() },
            parts,
            cwd: project.path.clone(),
            role: None,
            model: None,
            effort: None,
            autonomy,
            isolated: isolated.unwrap_or(autonomy != Autonomy::ReadOnly),
            // O PR pode ser de outro repositório: vai como referência, nunca como `source`.
            source: None,
            related,
            preset_id: preset.as_ref().map(|p| p.id),
            instructions: Some(bot_block(&bot, &projects, input.source, input.pull.as_ref(), origin)),
            delegates_to: None,
            after: None,
            start_at: None,
            repeat_daily: false,
            auto_retry: 0,
            review_with: None,
            review_of: None,
            criteria: Vec::new(),
            timeout_secs: None,
            // Subtarefa de um chat leva a marca dele, como no `delegate`.
            chat: parent.as_ref().is_some_and(|p| p.spec.chat),
            chat_kind: parent.as_ref().map(|p| p.spec.chat_kind).unwrap_or_default(),
            mcp_servers: Vec::new(),
            plugin_tools: Vec::new(),
            connections: None,
            skills: None,
            account: None,
            chosen_by: None,
        };
        let mut meta = BTreeMap::from([
            ("bot.id".to_owned(), bot.id.to_string()),
            ("bot.name".to_owned(), bot.name.clone()),
            ("bot.source".to_owned(), input.source.as_str().to_owned()),
        ]);
        if let Some(schedule) = input.schedule_id {
            meta.insert("schedule.id".to_owned(), schedule.to_string());
            // O nome mostra a origem no app; agendamento que sumiu fica só com o id.
            if let Ok(found) = self.schedule(schedule) {
                meta.insert("schedule.name".to_owned(), found.name);
            }
        }
        if let Some(pull) = &input.pull {
            meta.insert("bot.pull".to_owned(), pull.url());
        }
        match origin {
            Some(Origin::Task(task, _)) => {
                meta.insert("bot.task".to_owned(), task.id.to_string());
            }
            Some(Origin::Item(change)) => {
                meta.insert("bot.item_provider".to_owned(), change.provider.to_string());
                // Id e endereço longos demais para a `meta` ficam de fora: o item segue em `related`.
                let fits = |value: &str| value.len() <= crate::model::MAX_META_VALUE_LEN;
                if fits(&change.id) {
                    meta.insert("bot.item_id".to_owned(), change.id.clone());
                }
                if fits(&change.url) {
                    meta.insert("bot.item_url".to_owned(), change.url.clone());
                }
            }
            Some(Origin::Plugin(event)) => {
                meta.insert("bot.plugin".to_owned(), event.plugin.clone());
                meta.insert("bot.plugin_event".to_owned(), event.label.clone());
                if event.url.starts_with("https://") && event.url.len() <= crate::model::MAX_META_VALUE_LEN {
                    meta.insert("bot.plugin_url".to_owned(), event.url.clone());
                }
            }
            None => {}
        }
        let asked = input.origin.or(input.source.unattended().then_some(MessageOrigin::Automation));
        let options = SubmitOptions { meta, client_ref: input.client_ref.clone(), origin: asked, ..SubmitOptions::default() };
        let (task, created) = match &parent {
            Some(parent) => self.submit_bot_child(parent, spec, options, fallback)?,
            None => match self.submit_with(spec.clone(), options.clone()) {
                // Fora de um repositório (ou sem commits) não há worktree: roda na própria pasta.
                Err(ManagerError::Invalid(_)) if fallback && spec.isolated => {
                    self.submit_with(TaskSpec { isolated: false, ..spec }, options)?
                }
                other => other?,
            },
        };
        if !created {
            return Ok(task);
        }
        // A mãe parada (a conversa entre os turnos) passa a esperar a entrega; rodando, o fim do turno dela a conta.
        if let Some(parent) = &parent {
            self.deliver(parent.id);
        }
        let first = prompt.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_owned);
        // O disparo por PR leva o evento e o PR no título, nunca o texto do PR (é de terceiros).
        let what = match (input.source.event(), input.pull.as_ref(), origin) {
            (Some(event), Some(pull), _) if event.is_pull() => format!("{} {}", event_text(event), pull.label()),
            (_, _, Some(Origin::Task(task, _))) => format!("{} {}", event_text(TriggerEvent::TaskFailed), short(task.id)),
            (_, _, Some(Origin::Item(change))) => format!("{} {}", event_text(TriggerEvent::WorkItemAdded), events::item_label(change)),
            (_, _, Some(Origin::Plugin(event))) => event.label.clone(),
            _ if input.source == RunSource::Schedule && first.is_none() => "execução agendada".to_owned(),
            _ => first.unwrap_or_else(|| "execução".to_owned()),
        };
        let title = clip(&format!("{}: {what}", bot.name), 300);
        let title: String = title.chars().take(super::chat::MAX_TITLE_CHARS).collect();
        match self.rename_task(task.id, Some(title)) {
            Ok(task) => Ok(task),
            Err(e) => {
                tracing::warn!(task = %task.id, "não deu para dar nome à execução do bot: {e}");
                Ok(task)
            }
        }
    }

    /// A execução pedida por `parent` (`BotRunInput::parent_id`): subtarefa invocada por ela (a entrega é dela, ADR
    /// 0022), sob a trava da árvore da conferência dos limites (`check_tree_room`) até a gravação, como o `delegate`.
    /// `fallback`: sem escolha de worktree, a pasta fora de um repositório roda sem. O `client_ref` que já tem tarefa
    /// devolve a dela.
    pub(super) fn submit_bot_child(&self, parent: &Task, spec: TaskSpec, options: SubmitOptions, fallback: bool) -> Result<(Task, bool)> {
        crate::model::validate_meta(&options.meta).map_err(ManagerError::Invalid)?;
        let _claim = self.inner.claims.lock(parent.root());
        let _parent_claim = (parent.root() != parent.id).then(|| self.inner.claims.lock(parent.id));
        if let Some(client_ref) = &options.client_ref {
            crate::model::valid_client_ref(client_ref).map_err(ManagerError::Invalid)?;
            if let Some(existing) = self.inner.store.task_by_client_ref(client_ref)? {
                return Ok((existing, false));
            }
        }
        // Relida sob a trava: o estado que vale é o de agora.
        let parent = self.get_task(parent.id)?;
        if parent.status == crate::model::TaskStatus::Cancelled {
            return Err(invalid("a tarefa que pede foi cancelada: o resultado não teria para onde voltar".to_owned()));
        }
        self.check_tree_room(&parent)?;
        let options = SubmitOptions { invoked: true, ..options };
        let submit = |spec| self.submit_inner_with(spec, None, Some(&parent), None, options.clone());
        let task = match submit(spec.clone()) {
            Err(ManagerError::Invalid(_)) if fallback && spec.isolated => submit(TaskSpec { isolated: false, ..spec })?,
            other => other?,
        };
        Ok((task, true))
    }

    /// As últimas mensagens da conversa `id`, que vão com o pedido ao bot.
    fn conversation_part(&self, id: Uuid) -> Result<Option<MessagePart>> {
        Ok(crate::bots::conversation_context(&self.inner.store.events(id, None)?).map(|text| MessagePart::Conversation { text }))
    }

    /// Continua uma execução do bot pedida por `input.parent_id` (`BotRunInput::continue_id`): o pedido vai como nova
    /// instrução da mesma sessão, invocada pela mãe (o resultado volta a ela, ADR 0022). A execução precisa ser deste
    /// bot, filha da mãe e estar parada.
    fn bot_continue(&self, bot: &Bot, input: &BotRunInput, child: Uuid) -> Result<Task> {
        let parent = input.parent_id.ok_or_else(|| invalid("continuar pede a tarefa que pede (`parent_id`)"))?;
        let prompt = input.prompt.trim();
        if crate::model::is_blank(prompt, &input.parts) {
            return Err(invalid(format!("diga o que o bot {} deve fazer agora", bot.name)));
        }
        if prompt.len() > MAX_RUN_PROMPT {
            return Err(invalid(format!("o pedido ao bot tem no máximo {MAX_RUN_PROMPT} bytes")));
        }
        let run = self.get_task(child)?;
        if run.parent_id != Some(parent) || run.meta.get("bot.id") != Some(&bot.id.to_string()) {
            return Err(invalid(format!("essa execução não é um pedido desta tarefa ao bot {}", bot.name)));
        }
        let mut options = super::MessageOptions { parts: input.parts.clone(), origin: input.origin, ..Default::default() };
        if input.context {
            options.parts.extend(self.conversation_part(parent)?);
        }
        let task = {
            let _parent_claim = self.inner.claims.lock(parent);
            if self.get_task(parent)?.status == crate::model::TaskStatus::Cancelled {
                return Err(invalid("a tarefa que pede foi cancelada: o resultado não teria para onde voltar"));
            }
            let _claim = self.inner.claims.lock(child);
            self.send_locked(child, prompt.to_owned(), options, super::chat::TurnOrigin::Invoked(parent))?
        };
        // A mãe parada volta a esperar a entrega, como no primeiro pedido.
        self.deliver(parent);
        Ok(task)
    }

    /// `ask_bot` de uma tarefa (MCP): o pedido direto ao bot (nome ou começo do id), no `project` (nome ou começo do
    /// id) ou no da casa dele, como subtarefa de `parent`, que precisa estar rodando. Só num projeto que o bot alcança.
    pub fn ask_bot_from_task(&self, parent: Uuid, bot: &str, prompt: &str, project: Option<&str>) -> Result<Task> {
        if !self.inner.running.lock().unwrap().contains_key(&parent) {
            return Err(invalid("só uma tarefa em execução pode pedir a um bot".to_owned()));
        }
        let bots = self.bots()?;
        let bot = super::hub::find_by_name(&bots, bot, |b| (b.name.as_str(), b.id))
            .map_err(|why| invalid(format!("bot `{}` {why}; veja `list_bots`", bot.trim())))?;
        let projects = self.projects()?;
        let project = project
            .map(|query| {
                super::hub::find_by_name(&projects, query, |p| (p.name.as_str(), p.id))
                    .map_err(|why| invalid(format!("projeto `{}` {why}", query.trim())))
            })
            .transpose()?;
        if let Some(project) = project
            && !bot.reaches(project.id)
        {
            return Err(invalid(format!(
                "o bot {} não alcança o projeto {}: ele roda no projeto da casa e nos dos vínculos dele",
                bot.name, project.name
            )));
        }
        let input = BotRunInput {
            prompt: prompt.to_owned(),
            project_id: project.map(|p| p.id),
            source: RunSource::Manual,
            parent_id: Some(parent),
            origin: Some(MessageOrigin::Agent),
            ..BotRunInput::default()
        };
        self.bot_run(bot.id, input)
    }

    /// A autonomia de uma execução sem ninguém olhando: a menor entre a do preset, o teto (`ceiling`) de
    /// cada vínculo do bot e o teto do projeto onde roda (`terminal_delegation`).
    fn bot_unattended_autonomy(&self, bot: &Bot, project: &Project, preset: Autonomy) -> Result<Autonomy> {
        let mut autonomy = preset;
        for link in &bot.links {
            autonomy = autonomy.min(link.ceiling);
        }
        if let Some(ceiling) = self.terminal_delegation()?.get(&project.id).copied().flatten() {
            autonomy = autonomy.min(ceiling);
        }
        Ok(autonomy)
    }

    /// As tarefas do bot (`meta` `bot.id`), das mais recentes para as mais antigas; `limit` vai até 200.
    pub fn bot_runs(&self, bot: Uuid, limit: usize) -> Result<Vec<Task>> {
        self.bot(bot)?;
        let meta = [("bot.id".to_owned(), bot.to_string())];
        self.list_tasks_with_meta(limit.clamp(1, MAX_RUNS), None, &TaskFilter::default(), &meta, None)
    }

    /// Os bots com o estado para a lista: execuções em andamento, a última e as recentes (uma consulta para todos os
    /// bots, `Store::bot_overview`) e o próximo agendamento ligado que pede ao bot.
    pub fn bot_summaries(&self) -> Result<Vec<BotSummary>> {
        let schedules = self.schedules()?;
        // As execuções de todos os bots de uma vez: as últimas de cada um e quantas não assentaram.
        let mut runs = self.inner.store.bot_overview(MAX_RECENT_RUNS)?;
        let mut out = Vec::new();
        for bot in self.bots()? {
            let (running, recent) = runs.remove(&bot.id).unwrap_or_default();
            let last_run = recent.first().map(|t| t.created_at);
            let next_schedule = schedules
                .iter()
                .filter(|s| s.enabled)
                .filter(|s| matches!(&s.target, crate::schedules::ScheduleTarget::Bot { bot_id, .. } if *bot_id == bot.id))
                .filter_map(|s| s.next_run)
                .min();
            out.push(BotSummary {
                running,
                last_run,
                next_schedule,
                recent: recent.iter().map(RecentRun::of).collect(),
                bot,
            });
        }
        Ok(out)
    }

    // --------------------------------------------------------------- gatilhos

    /// Uma volta dos gatilhos de PR do bot (regras no `//!`): devolve o que disparou, com o que cada ação abriu.
    /// A falha do provedor num repositório fica no log e não impede os outros.
    pub async fn bot_watch_pulls(&self, bot: Uuid) -> Result<Vec<PullFire>> {
        let bot = off_runtime(|| self.bot(bot))?;
        let enabled: Vec<BotTrigger> = if bot.paused {
            Vec::new()
        } else {
            bot.triggers.iter().filter(|t| t.enabled && t.event.is_pull()).cloned().collect()
        };
        let keep: Vec<Uuid> = enabled.iter().map(|t| t.id).collect();
        if enabled.is_empty() {
            off_runtime(|| self.inner.store.write_bots(|tx| Ok(db::forget_seen(tx, bot.id, &[], None)?)))?;
            return Ok(Vec::new());
        }
        // Os repositórios de origem dos vínculos, sem repetir.
        let projects = off_runtime(|| self.projects())?;
        let mut repos: Vec<(Project, RepoId)> = Vec::new();
        // Com o provedor desligado não há consulta, mas o que já foi visto fica: religado, continua de onde parou.
        let mut paused: Vec<String> = Vec::new();
        for link in &bot.links {
            let Some(project) = projects.iter().find(|p| p.id == link.from_project) else { continue };
            match pulls_of(&self.inner.providers, project) {
                Ok(repo) => {
                    if !repos.iter().any(|(_, known)| known.same(&repo)) {
                        repos.push((project.clone(), repo));
                    }
                }
                Err(e) => {
                    tracing::debug!(bot = %bot.id, "sem gatilhos de PR em {}: {e}", project.name);
                    if let Ok(Some(remote)) = crate::providers::detect(std::path::Path::new(&project.path)) {
                        paused.push(home_of(&RepoId::from(&remote)));
                    }
                }
            }
        }
        // O repositório que saiu dos vínculos é esquecido: devolvido, recomeça pela primeira volta.
        let homes: Vec<String> = repos.iter().map(|(_, repo)| home_of(repo)).chain(paused).collect();
        off_runtime(|| self.inner.store.write_bots(|tx| Ok(db::forget_seen(tx, bot.id, &keep, Some(&homes))?)))?;
        let wants_merged = enabled.iter().any(|t| t.event == TriggerEvent::PullMerged);
        let mut fires = Vec::new();
        for (project, repo) in repos {
            let home = home_of(&repo);
            let open = match events::list(&self.inner.providers, &repo, false).await {
                Ok(open) => open,
                Err(e) => {
                    tracing::warn!(bot = %bot.id, "gatilhos de PR: não deu para listar os PRs de {}: {e}", repo.full());
                    continue;
                }
            };
            let merged = if wants_merged {
                events::list(&self.inner.providers, &repo, true).await.unwrap_or_else(|e| {
                    tracing::warn!(bot = %bot.id, "gatilhos de PR: não deu para listar os PRs mesclados de {}: {e}", repo.full());
                    Vec::new()
                })
            } else {
                Vec::new()
            };
            let mut checks = SeenChecks::default();
            for trigger in &enabled {
                let rows = off_runtime(|| self.inner.store.read_bots(|conn| db::seen(conn, bot.id, trigger.id, &home)))?;
                let primed = rows.iter().find(|r| r.number == 0).map(|r| r.at);
                let known: Vec<(Seen, chrono::DateTime<Utc>)> = rows
                    .iter()
                    .filter(|r| r.number > 0)
                    .map(|r| (Seen { number: r.number, head_sha: r.head_sha.clone(), state: SeenState::parse(&r.state), failed: r.failed }, r.at))
                    .collect();
                let seen: Vec<Seen> = known.iter().map(|(seen, _)| seen.clone()).collect();
                let plan = if trigger.event.is_checks() {
                    let due = |pull: &&ListedPull| {
                        let before = known.iter().find(|(seen, _)| seen.number == pull.pull.number).map(|(seen, at)| (seen, *at));
                        events::checks_due(trigger.event, before, &pull.head_sha, Utc::now())
                    };
                    self.bot_read_checks(bot.id, &repo, open.iter().filter(due), &mut checks).await;
                    events::plan_checks(trigger.event, primed, &seen, &open, &checks.found)
                } else {
                    events::plan(trigger.event, primed, &seen, &open, &merged)
                };
                for pull in &plan.stuck {
                    let what = format!(
                        "{} ({}): falhou mais de {} vezes seguidas, e o gatilho parou neste PR até o CI passar",
                        event_text(trigger.event), pull.label(), events::MAX_FAILED_IN_A_ROW
                    );
                    off_runtime(|| self.bot_event_fire(bot.id, BotEventKind::TriggerFailed, &what));
                }
                // O PR barrado pelo teto por hora não fica lembrado: a volta seguinte tenta de novo.
                let mut capped: HashSet<u32> = HashSet::new();
                for pull in &plan.fire {
                    let (outcome, over) = off_runtime(|| self.bot_fire(&bot, trigger, &project, pull));
                    if over {
                        capped.insert(pull.pull.number);
                    }
                    fires.push(PullFire {
                        bot: bot.id,
                        trigger: trigger.id,
                        event: trigger.event,
                        pull: pull.pull.clone(),
                        outcome,
                    });
                }
                let mut remember: Vec<SeenRow> = plan
                    .remember
                    .iter()
                    .filter(|s| !capped.contains(&s.number))
                    .map(|s| SeenRow {
                        number: s.number,
                        head_sha: s.head_sha.clone(),
                        state: s.state.as_str().to_owned(),
                        at: Utc::now(),
                        failed: s.failed,
                    })
                    .collect();
                if primed.is_none() {
                    remember.push(SeenRow { number: 0, head_sha: String::new(), state: "primed".to_owned(), at: Utc::now(), failed: 0 });
                }
                off_runtime(|| {
                    self.inner.store.write_bots(|tx| {
                        for row in &remember {
                            db::remember(tx, bot.id, trigger.id, &home, row)?;
                        }
                        Ok(())
                    })
                })?;
            }
        }
        Ok(fires)
    }

    /// Lê no provedor os checks dos `due` que esta volta ainda não leu. Para na primeira falha: sem rede ou sem acesso, os outros dariam no
    /// mesmo.
    async fn bot_read_checks(&self, bot: Uuid, repo: &RepoId, due: impl Iterator<Item = &ListedPull>, read: &mut SeenChecks) {
        for pull in due {
            let number = pull.pull.number;
            if read.failed || read.found.contains_key(&number) {
                continue;
            }
            match pulls::view(&self.inner.providers, Capability::Pulls, repo, number).await {
                Ok(view) => match view.checks_error {
                    Some(why) => {
                        read.failed = true;
                        let what = format!("CI de {}: não deu para ler os checks", repo.full());
                        // Uma vez por dia: a vigia passa a cada poucos minutos, e o motivo é o mesmo.
                        let since = Utc::now() - chrono::Duration::hours(24);
                        let told = |event: &crate::bots::BotEvent| event.at > since && event.text.starts_with(&what);
                        if !off_runtime(|| self.bot_events(bot, 50)).is_ok_and(|events| events.iter().any(told)) {
                            off_runtime(|| self.bot_event_fire(bot, BotEventKind::TriggerFailed, &format!("{what}: {why}")));
                        }
                    }
                    // Chegou um commit entre a lista e esta leitura: os checks são dele, e a volta seguinte o vê.
                    None if !view.commit.eq_ignore_ascii_case(&pull.head_sha) => {}
                    None => drop(read.found.insert(number, view.checks.unwrap_or_default())),
                },
                Err(e) => {
                    read.failed = true;
                    tracing::warn!(%bot, "gatilhos de CI: não deu para ler os checks de {}: {e}", pull.pull.label());
                }
            }
        }
    }

    /// A ação de um gatilho para um PR, com o evento no histórico do bot. O erro vira texto: a vigia não insiste, menos
    /// quando o teto por hora barrou a execução (o `bool`), que a volta seguinte tenta de novo.
    fn bot_fire(&self, bot: &Bot, trigger: &BotTrigger, project: &Project, pull: &ListedPull) -> (std::result::Result<Opened, String>, bool) {
        let label = pull.pull.label();
        let what = event_text(trigger.event);
        let sha = &pull.head_sha[..pull.head_sha.len().min(12)];
        let input = BotRunInput {
            prompt: events::expand(&trigger.prompt, pull, &bot.name),
            // Sem projeto da casa, a execução roda no repositório do PR.
            project_id: Some(bot.home_project.unwrap_or(project.id)),
            source: trigger.event.into(),
            schedule_id: None,
            // O resultado do CI e o merge entram na chave: nenhum dos dois traz commit novo, e trocar o evento do gatilho não
            // pode reaproveitar a execução do outro no mesmo commit.
            client_ref: Some(format!(
                "bot:{}:{}:{}:{sha}{}",
                bot.id, trigger.id, pull.pull.number,
                if trigger.event.is_checks() || trigger.event == TriggerEvent::PullMerged {
                    format!(":{}", RunSource::from(trigger.event).as_str())
                } else {
                    String::new()
                }
            )),
            pull: Some(pull.pull.clone()),
            parent_id: None,
            context: false,
            continue_id: None,
            ..BotRunInput::default()
        };
        let fill = |text: &str| events::fill(events::pull_names(text, pull, &bot.name), || events::pull_data(pull));
        let result = self.bot_trigger_run(bot, trigger, input, None, &fill);
        let capped = matches!(result, Err(EventRunError::Capped(_)));
        let (kind, text) = match &result {
            Ok(opened) => (BotEventKind::TriggerFired, format!("{what} ({label}): {}", opened_text(opened))),
            Err(EventRunError::Capped(reason)) => (BotEventKind::TriggerFailed, format!("{what} ({label}): {reason}; tenta de novo depois")),
            Err(e) => (BotEventKind::TriggerFailed, format!("{what} ({label}): a ação falhou: {e}")),
        };
        self.bot_event_fire(bot.id, kind, &text);
        (result.map_err(|e| e.to_string()), capped)
    }

    /// O disparo no histórico do bot; a falha ao gravar fica só no log.
    fn bot_event_fire(&self, bot: Uuid, kind: BotEventKind, text: &str) {
        if let Err(e) = self.inner.store.write_bots(|tx| event(tx, bot, kind, text)) {
            tracing::warn!(%bot, "não deu para gravar o evento do gatilho: {e}");
        }
    }

    /// Um bot que não está pausado espera itens novos: a vigia dos boards não desacelera sem ninguém olhando.
    pub fn bots_await_items(&self) -> Result<bool> {
        let waits = |t: &BotTrigger| t.enabled && t.event == TriggerEvent::WorkItemAdded;
        Ok(self.bots()?.iter().any(|bot| !bot.paused && bot.triggers.iter().any(waits)))
    }

    /// Os gatilhos `task_failed` para a tarefa que acabou de falhar (regras no `//!`). Quem chama já viu a passagem
    /// para `failed` (`events::FailedTracker`); aqui se confere o resto: tarefa de usuário, projeto ao alcance e
    /// execução ainda não aberta. Bloqueia (banco).
    pub fn bot_task_failed(&self, task: &Task) -> Result<Vec<TriggerFire>> {
        if !events::task_can_trigger(task) {
            return Ok(Vec::new());
        }
        let bots: Vec<Bot> = self.bots()?.into_iter().filter(|b| !b.paused && b.triggers.iter().any(|t| t.enabled && t.event == TriggerEvent::TaskFailed)).collect();
        if bots.is_empty() {
            return Ok(Vec::new());
        }
        let Some(project) = self.project_for(&task.spec.cwd)? else { return Ok(Vec::new()) };
        let subject = format!("tarefa {}", short(task.id));
        let root = self.retry_root(task);
        let mut fires = Vec::new();
        for bot in bots.iter().filter(|b| b.reaches(project.id)) {
            for trigger in bot.triggers.iter().filter(|t| t.enabled && t.event == TriggerEvent::TaskFailed) {
                let client_ref = events::task_ref(bot.id, trigger.id, root);
                if self.event_served(&client_ref)? {
                    continue;
                }
                let input = BotRunInput {
                    prompt: events::expand_task(&trigger.prompt, task, &project.name, &bot.name),
                    project_id: Some(project.id),
                    source: RunSource::TaskFailed,
                    schedule_id: None,
                    client_ref: Some(client_ref),
                    pull: None,
                    parent_id: None,
                    context: false,
                    continue_id: None,
                    ..BotRunInput::default()
                };
                let fill = |text: &str| events::fill(events::task_names(text, task, &project.name, &bot.name), || events::task_data(task, &project.name));
                let outcome = self.bot_trigger_run(bot, trigger, input, Some(Origin::Task(task, &project.name)), &fill);
                fires.push(self.event_fire(bot, trigger, subject.clone(), outcome));
            }
        }
        Ok(fires)
    }

    /// A primeira tarefa da cadeia de reenvios (`retry_of`) da tarefa; a apagada encerra a cadeia.
    fn retry_root(&self, task: &Task) -> Uuid {
        let mut root = task.id;
        let mut previous = task.retry_of;
        // Teto contra uma cadeia circular num banco estragado.
        for _ in 0..100 {
            let Some(id) = previous else { break };
            root = id;
            previous = self.inner.store.get_task(id).ok().flatten().and_then(|t| t.retry_of);
        }
        root
    }

    /// Os gatilhos `work_item_added` para uma leitura de um board pela vigia dos work items (regras no `//!`): `board` é a
    /// chave do board, `projects` os projetos que o veem e `items` a lista lida. Toda leitura que deu certo passa por
    /// aqui, também a primeira depois de subir: o que cada gatilho viu fica no banco (`bot_item_seen`). Bloqueia (banco).
    pub fn bot_work_board(&self, board: &str, projects: &[Uuid], items: &[WorkItem]) -> Result<Vec<TriggerFire>> {
        let mut fires = Vec::new();
        for bot in self.bots()?.into_iter().filter(|b| !b.paused) {
            let triggers: Vec<&BotTrigger> = bot
                .triggers
                .iter()
                .filter(|t| t.enabled && t.event == TriggerEvent::WorkItemAdded)
                .collect();
            if triggers.is_empty() {
                continue;
            }
            // A casa, se o board é dela; senão o primeiro projeto do board que o bot alcança.
            let project = bot
                .home_project
                .filter(|home| projects.contains(home))
                .or_else(|| projects.iter().copied().find(|p| bot.reaches(*p)));
            let Some(project) = project else { continue };
            for trigger in triggers {
                let (primed, seen) = self.inner.store.read_bots(|conn| db::item_seen(conn, bot.id, trigger.id, board))?;
                for item in events::new_items(primed, &seen, items) {
                    let change = events::added_change(item, projects);
                    let client_ref = events::item_ref(bot.id, trigger.id, &change);
                    if self.event_served(&client_ref)? {
                        continue;
                    }
                    let old = self.inner.store.task_by_client_ref(&events::old_item_ref(bot.id, trigger.id, &change))?;
                    if old.is_some_and(|t| events::served(&change.provider, t.meta.get("bot.item_url").map(String::as_str), &change.url)) {
                        continue;
                    }
                    let input = BotRunInput {
                        prompt: events::expand_item(&trigger.prompt, &change, &bot.name),
                        project_id: Some(project),
                        source: RunSource::WorkItemAdded,
                        schedule_id: None,
                        client_ref: Some(client_ref),
                        pull: None,
                        parent_id: None,
                        context: false,
                        continue_id: None,
                        ..BotRunInput::default()
                    };
                    // O item barrado pelo teto por hora fica visto: só o histórico do bot o registra.
                    let fill = |text: &str| events::fill(events::item_names(text, &change, &bot.name), || events::item_data(&change));
                    let outcome = self.bot_trigger_run(&bot, trigger, input, Some(Origin::Item(&change)), &fill);
                    fires.push(self.event_fire(&bot, trigger, events::item_label(&change), outcome));
                }
                let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
                let first = primed.is_none().then(Utc::now);
                self.inner.store.write_bots(|tx| Ok(db::remember_items(tx, bot.id, trigger.id, board, &ids, first)?))?;
            }
        }
        Ok(fires)
    }

    /// Os gatilhos `plugin_event` para o que um plugin avisou: cada bot não pausado que o escolheu abre uma execução, uma vez por
    /// `key`, no projeto do evento (se o bot o alcança) ou na casa dele. O teto por hora vale aqui também. Bloqueia (banco).
    pub fn bot_plugin_event(&self, event: &events::PluginEvent) -> Result<Vec<TriggerFire>> {
        let wanted = |t: &&BotTrigger| {
            t.enabled && t.event == TriggerEvent::PluginEvent && t.source.as_ref().is_some_and(|s| s.plugin == event.plugin && s.trigger == event.trigger)
        };
        let mut fires = Vec::new();
        for bot in self.bots()?.into_iter().filter(|b| !b.paused && event.project.is_none_or(|p| b.reaches(p))) {
            for trigger in bot.triggers.iter().filter(wanted) {
                let client_ref = events::plugin_ref(bot.id, trigger.id, event);
                if self.event_served(&client_ref)? {
                    continue;
                }
                let input = BotRunInput {
                    prompt: events::expand_plugin(&trigger.prompt, event, &bot.name),
                    project_id: event.project,
                    source: RunSource::PluginEvent,
                    client_ref: Some(client_ref),
                    ..BotRunInput::default()
                };
                let fill = |text: &str| events::fill(events::plugin_names(text, event, &bot.name), || events::plugin_data(event));
                let outcome = self.bot_trigger_run(&bot, trigger, input, Some(Origin::Plugin(event)), &fill);
                fires.push(self.event_fire(&bot, trigger, event.label.clone(), outcome));
            }
        }
        Ok(fires)
    }

    /// O disparo de um gatilho fora de PR, com o evento no histórico do bot.
    fn event_fire(&self, bot: &Bot, trigger: &BotTrigger, subject: String, outcome: std::result::Result<Opened, EventRunError>) -> TriggerFire {
        let what = event_text(trigger.event);
        let (kind, text) = match &outcome {
            Ok(opened) => (BotEventKind::TriggerFired, format!("{what} ({subject}): {}", opened_text(opened))),
            Err(EventRunError::Capped(reason)) => (BotEventKind::TriggerFailed, format!("{what} ({subject}): {reason}")),
            Err(e) => (BotEventKind::TriggerFailed, format!("{what} ({subject}): a ação falhou: {e}")),
        };
        self.bot_event_fire(bot.id, kind, &text);
        TriggerFire {
            bot: bot.id,
            trigger: trigger.id,
            event: trigger.event,
            subject,
            outcome: outcome.map_err(|e| e.to_string()),
        }
    }
}

impl Manager {
    /// Tira dos bots o preset ou o projeto que acabou de ser apagado: sem isso, salvar o bot (pausar, editar)
    /// seria recusado pela referência que não existe mais. Os vínculos que apontam para o projeto continuam
    /// cadastrados (o usuário decide o que fazer com eles na tela de Vínculos).
    pub(super) fn drop_from_bots(&self, preset: Option<Uuid>, project: Option<Uuid>) {
        let clear = |slot: &mut Option<Uuid>, gone: Option<Uuid>| {
            let hit = gone.is_some() && *slot == gone;
            if hit {
                *slot = None;
            }
            hit
        };
        let result = self.inner.store.write_bots(|tx| {
            let mut any = false;
            for mut bot in db::bots(tx)? {
                let mut changed = clear(&mut bot.preset_id, preset);
                changed |= clear(&mut bot.home_project, project);
                if changed {
                    bot.updated_at = Utc::now();
                    db::save_bot(tx, &bot)?;
                    any = true;
                }
            }
            Ok(any)
        });
        match result {
            Ok(true) => self.publish(BusMessage::BotsChanged),
            Ok(false) => {}
            Err(e) => tracing::warn!("não deu para tirar dos bots o preset ou projeto apagado: {e}"),
        }
    }
}
