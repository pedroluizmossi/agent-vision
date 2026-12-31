//! O que o assistente opera além das tarefas: serviços, workflows, agendamentos, bots, as perguntas dos agents (ADR 0111) e as
//! preferências do usuário (ADR 0108).
//!
//! - **Aqui só se confere e se chama.** Quem executa é a função que já atende o app, a CLI e os bots: nada existe só para ele.
//! - **Serviço, workflow e pedido a um bot seguem o nível.** O agendamento roda depois sem ninguém olhando, e a resposta a uma
//!   pergunta fala pelo usuário (ADR 0053): os dois pedem o clique em qualquer nível, e é o clique que os executa.
//! - **Chamado de uma conversa só leitura**, o que escreve ou mexe num serviço pede o clique: a menção não sobe o acesso dela.
//! - **O cartão mostra o que vai rodar**: o alvo achado pelo nome, o acesso, a primeira data e o pedido inteiro. O que mudou depois do pedido
//!   (o agendamento, a preferência, o acesso do workflow ou do bot) recusa o clique, em vez de desfazer o que o usuário fez.

use chrono::{DateTime, Local, NaiveDateTime, TimeZone};

use super::*;
use crate::bots::{Bot, BotRunInput, RunSource};
use crate::manager::bot_registry::conflict;
use crate::manager::hub::find_by_name;
use crate::manager::watches::Watching;
use crate::manager::workflows::{Opened, WorkflowInfo, WorkflowOrigin, WorkflowRequest, max_autonomy};
use crate::model::ServiceConfig;
use crate::preferences::{self, Preference, PreferenceInput, PreferenceSource, RuleOwner};
use crate::questions::{AgentQuestion, QuestionAnswer};
use crate::schedules::{self, Recurrence, Schedule, ScheduleInput, ScheduleTarget};
use crate::store::WorkflowRunFilter;
use crate::workflows::{self, WorkflowRun};

/// Execuções que `workflows` mostra junto com a biblioteca.
const MAX_RUNS: usize = 10;
/// Passos e caracteres de cada saída em `workflow_report`.
const MAX_STEPS: usize = 60;
const MAX_STEP_CHARS: usize = 1_500;

/// O motivo do clique para o que passa do acesso da conversa que chamou o assistente.
fn above_caller(conversation: &Task, needed: Autonomy, what: &str) -> Option<String> {
    (within_caller(conversation, needed) < needed).then(|| format!("{what} mais acesso do que esta conversa tem"))
}

/// O acesso que o pedido mostrou ao usuário.
fn shown_access(arguments: &Value) -> Autonomy {
    serde_json::from_value(arguments["autonomy"].clone()).unwrap_or(Autonomy::ReadOnly)
}

fn first_line(prompt: &str) -> &str {
    prompt.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default()
}

/// `: pedido`, ou nada sem ele.
fn asked(prompt: &str) -> String {
    match first_line(prompt) {
        "" => String::new(),
        line => format!(": {}", assistant::clip(line, 160)),
    }
}

/// Os textos `nome=valor` de uma lista.
fn pairs(arguments: &Value, field: &str) -> Result<BTreeMap<String, String>> {
    let Some(list) = arguments[field].as_array() else { return Ok(BTreeMap::new()) };
    list.iter()
        .map(|item| {
            let (name, value) = item.as_str().and_then(|text| text.split_once('=')).ok_or_else(|| invalid(format!("cada item de `{field}` é um texto `nome=valor`")))?;
            Ok((name.trim().to_owned(), value.to_owned()))
        })
        .collect()
}

/// `seg`, `segunda`, `mon` ou `1`; 1 é a segunda.
fn weekday(text: &str) -> Option<u8> {
    let name = text.trim().to_lowercase().replace('á', "a");
    if let Ok(number) = name.parse::<u8>() {
        return (1..=7).contains(&number).then_some(number);
    }
    const NAMES: [[&str; 2]; 7] = [["seg", "mon"], ["ter", "tue"], ["qua", "wed"], ["qui", "thu"], ["sex", "fri"], ["sab", "sat"], ["dom", "sun"]];
    NAMES.iter().position(|names| names.iter().any(|start| name.starts_with(start))).map(|at| at as u8 + 1)
}

/// `2026-01-05T09:00` na hora do computador, uma data com fuso, ou `+90m`, `+2h` e `+1d` a partir de agora.
fn moment(text: &str, now: DateTime<Utc>) -> Result<DateTime<Utc>> {
    let wrong = || {
        invalid(format!(
            "data inválida: `{}`. Use AAAA-MM-DDTHH:MM, na hora do computador, ou +90m, +2h, +1d a partir de agora",
            assistant::clip(text, 40)
        ))
    };
    if let Some(ahead) = text.strip_prefix('+') {
        let unit = ahead.chars().last().ok_or_else(wrong)?;
        let number: i64 = ahead[..ahead.len() - unit.len_utf8()].trim().parse().map_err(|_| wrong())?;
        let step = match unit {
            'm' => chrono::Duration::try_minutes(number),
            'h' => chrono::Duration::try_hours(number),
            'd' => chrono::Duration::try_days(number),
            _ => None,
        };
        return step.and_then(|step| now.checked_add_signed(step)).ok_or_else(wrong);
    }
    if let Ok(at) = DateTime::parse_from_rfc3339(text) {
        return Ok(at.with_timezone(&Utc));
    }
    let local = ["%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M:%S"].iter().find_map(|format| NaiveDateTime::parse_from_str(text, format).ok());
    local.and_then(|at| Local.from_local_datetime(&at).earliest()).map(|at| at.with_timezone(&Utc)).ok_or_else(wrong)
}

/// Quando roda, pelos argumentos. `None`: nada foi dito.
fn recurrence(arguments: &Value, now: DateTime<Utc>) -> Result<Option<Recurrence>> {
    let Some(every) = text(arguments, "every") else {
        return match ["at", "minutes", "time", "weekdays", "day"].into_iter().find(|field| !arguments[*field].is_null()) {
            Some(field) => Err(invalid(format!("`{field}` precisa de `every`: once, interval, daily ou monthly"))),
            None => Ok(None),
        };
    };
    let number = |field: &str| arguments[field].as_u64().ok_or_else(|| invalid(format!("com `every` {every}, `{field}` é obrigatório")));
    let time = || required(arguments, "time").map(str::to_owned);
    let made = match every {
        "once" => Recurrence::Once { at: moment(required(arguments, "at")?, now)? },
        "interval" => Recurrence::Interval { minutes: u32::try_from(number("minutes")?).unwrap_or(u32::MAX) },
        "daily" => {
            let days = arguments["weekdays"].as_array().map(Vec::as_slice).unwrap_or_default();
            let weekdays = days
                .iter()
                .map(|day| {
                    let day = day.as_str().map_or_else(|| day.to_string(), str::to_owned);
                    weekday(&day).ok_or_else(|| invalid(format!("dia da semana inválido: `{}` (seg, ter, qua, qui, sex, sáb, dom)", assistant::clip(&day, 20))))
                })
                .collect::<Result<Vec<u8>>>()?;
            Recurrence::Daily { time: time()?, weekdays }
        }
        "monthly" => Recurrence::Monthly { day: u8::try_from(number("day")?).unwrap_or(u8::MAX), time: time()? },
        other => return Err(invalid(format!("`every` é once, interval, daily ou monthly, e não `{}`", assistant::clip(other, 20)))),
    };
    made.normalized().map(Some).map_err(invalid)
}

fn run_row(run: &WorkflowRun, projects: &[Project]) -> Value {
    json!({
        "id": run.id, "workflow": run.workflow, "title": run.title, "status": run.status,
        "project": projects.iter().find(|p| p.id == run.project).map(|p| p.name.as_str()),
        "started_at": run.started_at, "finished_at": run.finished_at, "error": run.error,
    })
}

impl Manager {
    /// O serviço `name`, no projeto dado ou no único que o tem.
    fn assistant_service(&self, arguments: &Value) -> Result<(ServiceConfig, Project)> {
        let projects = self.projects()?;
        let name = required(arguments, "name")?;
        let only = text(arguments, "project").map(|wanted| self.assistant_project(&projects, wanted).map(|p| p.id)).transpose()?;
        let all: Vec<(ServiceConfig, &Project)> =
            self.services(only)?.into_iter().filter_map(|s| projects.iter().find(|p| p.id == s.project_id).map(|p| (s, p))).collect();
        let mut found: Vec<&(ServiceConfig, &Project)> = all.iter().filter(|(s, _)| s.input.name.eq_ignore_ascii_case(name)).collect();
        match (found.pop(), found.is_empty()) {
            (Some((service, project)), true) => Ok((service.clone(), (*project).clone())),
            (Some(_), false) => Err(invalid(format!("mais de um projeto tem o serviço {name}: diga em `project` qual"))),
            (None, _) => {
                let names: Vec<String> = all.iter().map(|(s, p)| format!("{} ({})", s.input.name, p.name)).collect();
                Err(invalid(match names.as_slice() {
                    [] => format!("não há o serviço {}: nenhum está cadastrado", assistant::clip(name, 80)),
                    names => format!("não há o serviço {}; os cadastrados são: {}", assistant::clip(name, 80), assistant::clip(&names.join(", "), 1_500)),
                }))
            }
        }
    }

    /// As últimas linhas de um serviço, já sem segredos.
    pub(super) async fn assistant_service_output(&self, task: Uuid, arguments: &Value) -> Result<String> {
        let (mgr, wanted) = (self.clone(), arguments.clone());
        let (service, project) = super::super::blocking_op(move || {
            mgr.assistant_conversation(task)?;
            mgr.assistant_service(&wanted)
        })
        .await?;
        self.run_service_tool(project.id, "service_logs", json!({ "name": service.input.name, "lines": arguments["lines"] })).await
    }

    /// Sobe, para ou reinicia: o mesmo caminho das outras conversas, em nome do usuário.
    pub(super) async fn assistant_run_service(&self, arguments: &Value) -> Result<String> {
        let project = required(arguments, "project")?.parse().map_err(|_| invalid("pedido sem projeto"))?;
        let tool = match required(arguments, "action")? {
            "start" => "service_start",
            "stop" => "service_stop",
            _ => "service_restart",
        };
        self.run_service_tool(project, tool, json!({ "name": arguments["name"] })).await
    }

    fn assistant_workflow(&self, wanted: &str) -> Result<WorkflowInfo> {
        let library = self.workflows()?;
        let same = |w: &&WorkflowInfo| w.name.eq_ignore_ascii_case(wanted) || w.title.as_deref().is_some_and(|title| title.eq_ignore_ascii_case(wanted));
        library.iter().find(same).cloned().ok_or_else(|| {
            let names: Vec<&str> = library.iter().map(|w| w.name.as_str()).collect();
            invalid(match names.as_slice() {
                [] => "a biblioteca de workflows está vazia: o usuário cria um na tela Workflows".to_owned(),
                names => format!("não há o workflow {}; os da biblioteca são: {}", assistant::clip(wanted, 80), assistant::clip(&names.join(", "), 1_500)),
            })
        })
    }

    fn assistant_bot(&self, wanted: &str) -> Result<Bot> {
        find_by_name(&self.bots()?, wanted, |b| (b.name.as_str(), b.id))
            .cloned()
            .map_err(|why| invalid(format!("o bot {} {why}; veja os nomes em `bots`", assistant::clip(wanted, 80))))
    }

    fn assistant_schedule(&self, wanted: &str) -> Result<Schedule> {
        find_by_name(&self.schedules()?, wanted, |s| (s.name.as_str(), s.id))
            .cloned()
            .map_err(|why| invalid(format!("o agendamento {} {why}; veja os nomes em `schedules`", assistant::clip(wanted, 80))))
    }

    fn assistant_preference(&self, wanted: &str) -> Result<Preference> {
        let list = self.preferences()?;
        list.into_iter().find(|p| p.id.to_string() == wanted).ok_or_else(|| invalid("não há essa preferência; veja o id em `preferences`"))
    }

    /// O dono da regra, como o assistente o lê.
    pub(super) fn rule_owner_name(&self, owner: RuleOwner) -> String {
        match owner {
            RuleOwner::Everywhere => "todo agent".to_owned(),
            RuleOwner::Assistant => "Assistente".to_owned(),
            RuleOwner::Project { id } => self.project(id).map_or_else(|_| "um projeto apagado".to_owned(), |p| format!("projeto {}", p.name)),
            RuleOwner::Bot { id } => self.bot(id).map_or_else(|_| "um bot apagado".to_owned(), |b| format!("bot {}", b.name)),
        }
    }

    /// As leituras de workflows.
    pub(super) fn read_workflows(&self, projects: &[Project], tool: &str, arguments: &Value) -> Result<Value> {
        if tool == "workflow_report" {
            let id: Uuid = required(arguments, "id")?.parse().map_err(|_| invalid("`id` é o id da execução, de `workflows`"))?;
            let detail = self.workflow_run_report(id)?;
            if detail.steps.len() > MAX_STEPS {
                cuts::note();
            }
            let steps: Vec<Value> = detail
                .steps
                .iter()
                .take(MAX_STEPS)
                .map(|step| {
                    json!({
                        "step": step.step, "status": step.status, "task": step.task, "error": step.error,
                        "output": step.output.as_deref().map(|output| cuts::clip(output, MAX_STEP_CHARS)),
                        // O que espera a pessoa: a confirmação se responde na execução, e a pergunta, na conversa da tarefa.
                        "confirm": step.ask.as_ref().map(|ask| cuts::clip(&ask.message, MAX_STEP_CHARS)), "question_in": step.question,
                    })
                })
                .collect();
            let mut row = run_row(&detail.run, projects);
            row["inputs"] = json!(detail.run.inputs);
            row["steps"] = steps.into();
            return Ok(row);
        }
        let only = text(arguments, "project").map(|wanted| self.assistant_project(projects, wanted).map(|p| p.id)).transpose()?;
        let library: Vec<Value> = self
            .workflows()?
            .iter()
            .map(|w| {
                json!({
                    "name": w.name, "title": w.title, "description": w.description.as_deref().map(|d| assistant::clip(d, 300)), "inputs": w.inputs,
                    "error": w.errors.first().map(|e| e.message.as_str()),
                })
            })
            .collect();
        let runs = self.workflow_runs(&WorkflowRunFilter { project: only, limit: Some(MAX_RUNS), ..Default::default() })?;
        Ok(json!({ "workflows": library, "runs": runs.iter().map(|run| run_row(run, projects)).collect::<Vec<_>>() }))
    }

    /// O acesso com que o bot atende esta conversa ([`Manager::bot_run`]): o do agent dele ou o do projeto, sem passar do de quem chamou o
    /// assistente.
    fn assistant_bot_access(&self, conversation: &Task, bot: &Bot, project: &Project) -> Result<Autonomy> {
        let preset = match bot.preset_id {
            Some(id) => self.presets()?.into_iter().find(|p| p.id == id).map(|p| p.autonomy),
            None => None,
        };
        Ok(within_caller(conversation, preset.or(project.defaults.autonomy).unwrap_or_default()))
    }

    /// O pedido a um bot: o agent, a autonomia e a worktree são os dele.
    pub(super) fn assistant_prepare_bot(&self, conversation: &Task, project: &Project, wanted: &str, prompt: &str, arguments: &Value) -> Result<Value> {
        if let Some(field) = ["preset", "plan", "work_id", "autonomy", "isolated"].into_iter().find(|field| !arguments[*field].is_null()) {
            return Err(invalid(format!("`{field}` não combina com `bot`: o bot já tem o agent, a autonomia e a worktree dele")));
        }
        let bot = self.assistant_bot(wanted)?;
        if !bot.reaches(project.id) {
            return Err(invalid(format!("o bot {} não alcança o projeto {}: ele roda no projeto da casa e nos dos vínculos dele", bot.name, project.name)));
        }
        Ok(json!({
            "project": project.id, "project_name": project.name, "cwd": project.path, "prompt": prompt,
            "bot": bot.id, "agent_label": format!("bot {}", bot.name), "autonomy": self.assistant_bot_access(conversation, &bot, project)?,
        }))
    }

    /// Por que o pedido a um bot espera o clique: ele roda com o acesso dele, que pode passar do que vale ali.
    pub(super) fn bot_needs_click(&self, prepared: &Value) -> Result<Option<String>> {
        let autonomy = shown_access(prepared);
        let project = prepared["project"].as_str().and_then(|id| id.parse().ok());
        let ceiling = project.map(|id| self.terminal_ceiling_chosen(id)).transpose()?.flatten();
        Ok(ceiling.filter(|ceiling| autonomy > *ceiling).map(|_| "o bot roda com mais acesso que o teto do projeto".to_owned()))
    }

    pub(super) fn assistant_ask_bot(&self, conversation: &Task, project: &Project, bot: Uuid, arguments: &Value) -> Result<Task> {
        if self.assistant_bot_access(conversation, &self.bot(bot)?, project)? > shown_access(arguments) {
            return Err(conflict("o bot passou a ter mais acesso desde o pedido: peça de novo"));
        }
        let input = BotRunInput {
            prompt: required(arguments, "prompt")?.to_owned(),
            project_id: Some(project.id),
            source: RunSource::Manual,
            parent_id: Some(conversation.id),
            ..BotRunInput::default()
        };
        let task = self.bot_run(bot, input)?;
        // É desta conversa: mensagem e cancelamento seguem o nível, como no que ela delega.
        let mine = BTreeMap::from([(assistant::META_FROM.to_owned(), Some(conversation.id.to_string()))]);
        let task = self.set_meta(task.id, mine, None)?;
        self.deliver(conversation.id);
        Ok(task)
    }

    /// Os argumentos conferidos das mudanças deste arquivo, o motivo do clique e o projeto que elas mudam.
    pub(super) fn prepare_operation(&self, conversation: &Task, tool: &str, arguments: &Value) -> Result<(Value, Option<String>, Option<Uuid>)> {
        Ok(match tool {
            "service_control" => {
                let action = required(arguments, "action")?;
                if !["start", "stop", "restart"].contains(&action) {
                    return Err(invalid("`action` é start, stop ou restart"));
                }
                let (service, project) = self.assistant_service(arguments)?;
                if action != "stop" && service.input.vault_env.is_some() {
                    return Err(invalid(format!("o serviço {} usa credenciais do cofre: só o usuário o inicia, na janela Serviços", service.input.name)));
                }
                // Subir ou parar um servidor não é leitura, como nas ferramentas das outras conversas.
                let above = above_caller(conversation, Autonomy::Full, "mexer num serviço pede");
                (json!({ "name": service.input.name, "project": project.id, "project_name": project.name, "action": action }), above, Some(project.id))
            }
            "workflow_run" => {
                let projects = self.projects()?;
                let project = self.assistant_project(&projects, required(arguments, "project")?)?;
                let workflow = self.assistant_workflow(required(arguments, "workflow")?)?;
                let inputs = pairs(arguments, "inputs")?;
                let autonomy = self.check_workflow_call(&workflow.name, &inputs)?;
                let prepared = json!({
                    "workflow": workflow.name, "title": workflow.title.as_deref().unwrap_or(&workflow.name), "project": project.id,
                    "project_name": project.name, "inputs": inputs, "autonomy": autonomy,
                });
                (prepared, above_caller(conversation, autonomy, "o workflow pede"), Some(project.id))
            }
            "workflow_control" => {
                let id: Uuid = required(arguments, "id")?.parse().map_err(|_| invalid("`id` é o id da execução, de `workflows`"))?;
                let run = self.workflow_run(id)?.run;
                let action = required(arguments, "action")?;
                match (action, run.status.is_finished()) {
                    ("cancel", true) => return Err(invalid("a execução já terminou: não há o que cancelar")),
                    ("resume", false) => return Err(invalid("a execução ainda não terminou: não há o que retomar")),
                    ("cancel" | "resume", _) => {}
                    _ => return Err(invalid("`action` é cancel ou resume")),
                }
                let project = self.project(run.project)?;
                // Retomar roda de novo a definição que a execução guardou.
                let autonomy = workflows::load(&run.source).map_or(Autonomy::Full, |(workflow, _)| max_autonomy(&workflow));
                let prepared = json!({ "id": run.id, "title": run.label(), "project_name": project.name, "action": action, "autonomy": autonomy });
                let why = match run.origin_id == Some(conversation.id) {
                    false => Some("a execução não foi pedida por esta conversa".to_owned()),
                    true if action == "resume" => above_caller(conversation, autonomy, "o workflow pede"),
                    true => None,
                };
                (prepared, why, Some(run.project))
            }
            "question_answer" => {
                let target = self.assistant_target(arguments)?;
                let open: Vec<&AgentQuestion> = target.questions.iter().filter(|q| q.is_open()).collect();
                let question = match (arguments["question"].as_u64(), open.as_slice()) {
                    (_, []) => return Err(invalid("a tarefa não tem pergunta aberta: se o turno acabou com uma, responda com `task_message`")),
                    (Some(number), open) => {
                        *open.iter().find(|q| u64::from(q.number) == number).ok_or_else(|| invalid(format!("a pergunta #{number} não está aberta nesta tarefa")))?
                    }
                    (None, [one]) => *one,
                    (None, open) => {
                        let numbers: Vec<String> = open.iter().map(|q| format!("#{} {}", q.number, q.text)).collect();
                        return Err(invalid(format!("a tarefa tem mais de uma pergunta aberta: diga em `question` o número ({})", numbers.join("; "))));
                    }
                };
                let answer = question.answer_from(required(arguments, "answer")?);
                let said = question.answer_text(&answer).map_err(invalid)?;
                let prepared = json!({
                    "id": target.id, "title": task_title(&target), "number": question.number, "question": question.text,
                    "option": answer.option, "text": answer.text, "answer": said,
                });
                (prepared, Some("a resposta vai em seu nome".to_owned()), None)
            }
            "schedule_save" => (self.prepare_schedule(arguments)?, Some("roda depois, sem ninguém olhando".to_owned()), None),
            "schedule_control" => {
                let schedule = self.assistant_schedule(required(arguments, "schedule")?)?;
                let action = required(arguments, "action")?;
                if !["on", "off", "run", "delete"].contains(&action) {
                    return Err(invalid("`action` é on, off, run ou delete"));
                }
                (json!({ "id": schedule.id, "name": schedule.name, "action": action }), Some("muda o que roda sem ninguém olhando".to_owned()), None)
            }
            "preference_save" => {
                let line = preferences::clean(required(arguments, "text")?).map_err(invalid)?;
                let only_assistant = arguments["only_assistant"] == true;
                match (text(arguments, "project"), text(arguments, "preference")) {
                    (project, Some(_)) if project.is_some() || only_assistant => {
                        return Err(invalid("`preference` troca o texto de uma que existe, e ela continua de quem é: mande sem `project` nem `only_assistant`"));
                    }
                    (Some(_), _) if only_assistant => return Err(invalid("mande `project` ou `only_assistant`, não os dois")),
                    (None, None) if only_assistant => (json!({ "text": line, "only_assistant": true }), Some("vai nas suas conversas novas com o Assistente".to_owned()), None),
                    (Some(wanted), None) => {
                        let projects = self.projects()?;
                        let project = self.assistant_project(&projects, wanted)?;
                        let prepared = json!({ "text": line, "project": project.id, "project_name": project.name });
                        (prepared, Some("vai em toda tarefa nova do projeto".to_owned()), Some(project.id))
                    }
                    (_, wanted) => {
                        let before = wanted.map(|id| self.assistant_preference(id)).transpose()?;
                        let prepared = json!({ "text": line, "preference": before.as_ref().map(|p| p.id), "before": before.as_ref().map(|p| p.text.as_str()) });
                        let reason = match before.map(|p| p.owner).unwrap_or_default() {
                            RuleOwner::Everywhere => "vai em toda tarefa nova, de qualquer agent".to_owned(),
                            owner => format!("vai nas tarefas novas de {}", self.rule_owner_name(owner)),
                        };
                        (prepared, Some(reason), None)
                    }
                }
            }
            "preference_remove" => {
                let found = self.assistant_preference(required(arguments, "preference")?)?;
                (json!({ "preference": found.id, "text": found.text }), Some("deixa de valer nas tarefas novas".to_owned()), None)
            }
            other => return Err(invalid(format!("ferramenta desconhecida: {other}"))),
        })
    }

    /// Um agendamento novo, ou o que muda num que existe: o que não veio fica como está.
    fn prepare_schedule(&self, arguments: &Value) -> Result<Value> {
        let now = Utc::now();
        let projects = self.projects()?;
        let before = text(arguments, "schedule").map(|wanted| self.assistant_schedule(wanted)).transpose()?;
        let missing = |what: &str| invalid(format!("um agendamento novo precisa de {what}"));
        let name = text(arguments, "name").or(before.as_ref().map(|s| s.name.as_str())).ok_or_else(|| missing("`name`"))?.to_owned();
        let recurrence = recurrence(arguments, now)?.or(before.as_ref().map(|s| s.recurrence.clone())).ok_or_else(|| missing("`every`, com a hora"))?;
        let target = self
            .schedule_target(&projects, arguments, before.as_ref().map(|s| &s.target))?
            .or(before.as_ref().map(|s| s.target.clone()))
            .ok_or_else(|| missing("`project` e `prompt`, `bot` ou `workflow`"))?;
        let input = ScheduleInput {
            name,
            enabled: None,
            recurrence,
            target,
            catch_up: arguments["catch_up"].as_bool(),
            skip_if_running: arguments["skip_if_running"].as_bool(),
        };
        let input = self.checked_schedule(input, before.as_ref(), now)?;
        let mut what = self.schedule_what(&projects, &input.target)?;
        if let ScheduleTarget::Workflow { workflow, inputs, .. } = &input.target
            && let Ok(autonomy) = self.check_workflow_call(workflow, inputs)
        {
            what = format!("{what} ({})", autonomy_name(autonomy));
        }
        Ok(json!({
            "schedule": before.as_ref().map(|s| s.id), "name": input.name, "when": input.recurrence.text(), "what": what,
            "next_run": schedules::next_after(&input.recurrence, now, &Local), "prompt": input.target.prompt(), "input": input,
            "before": before.as_ref().map(Schedule::input),
        }))
    }

    /// O que o agendamento abre, pelos argumentos. `None`: nada foi dito, e fica o que era.
    fn schedule_target(&self, projects: &[Project], arguments: &Value, before: Option<&ScheduleTarget>) -> Result<Option<ScheduleTarget>> {
        let prompt = text(arguments, "prompt").map(str::to_owned);
        let project = text(arguments, "project").map(|wanted| self.assistant_project(projects, wanted).map(|p| p.id)).transpose()?;
        let preset = match text(arguments, "preset") {
            Some(wanted) => {
                let presets = self.presets()?;
                let found = find_by_name(&presets, wanted, |p| (p.name.as_str(), p.id));
                Some(found.map_err(|why| invalid(format!("o agent {} {why}; veja os nomes em `presets`", assistant::clip(wanted, 80))))?.id)
            }
            None => None,
        };
        if let Some(wanted) = text(arguments, "bot") {
            return Ok(Some(ScheduleTarget::Bot { bot_id: self.assistant_bot(wanted)?.id, prompt: prompt.unwrap_or_default() }));
        }
        let place = match before {
            Some(ScheduleTarget::Task { project_id, .. } | ScheduleTarget::Workflow { project_id, .. }) => Some(*project_id),
            _ => None,
        };
        let needs_project = || invalid("diga em `project` onde ele roda");
        if let Some(wanted) = text(arguments, "workflow") {
            let project_id = project.or(place).ok_or_else(needs_project)?;
            return Ok(Some(ScheduleTarget::Workflow { project_id, workflow: self.assistant_workflow(wanted)?.name, inputs: pairs(arguments, "inputs")? }));
        }
        if prompt.is_none() && project.is_none() && preset.is_none() && arguments["inputs"].is_null() {
            return Ok(None);
        }
        Ok(Some(match before {
            Some(ScheduleTarget::Bot { bot_id, prompt: old }) if project.is_none() && preset.is_none() => {
                ScheduleTarget::Bot { bot_id: *bot_id, prompt: prompt.unwrap_or_else(|| old.clone()) }
            }
            Some(ScheduleTarget::Workflow { project_id, workflow, inputs }) if prompt.is_none() && preset.is_none() => {
                let inputs = inputs.clone().into_iter().chain(pairs(arguments, "inputs")?).collect();
                ScheduleTarget::Workflow { project_id: project.unwrap_or(*project_id), workflow: workflow.clone(), inputs }
            }
            Some(ScheduleTarget::Task { project_id, preset_id, prompt: old }) => ScheduleTarget::Task {
                project_id: project.unwrap_or(*project_id),
                preset_id: preset.or(*preset_id),
                prompt: prompt.unwrap_or_else(|| old.clone()),
            },
            _ => ScheduleTarget::Task {
                project_id: project.ok_or_else(needs_project)?,
                preset_id: preset,
                prompt: prompt.ok_or_else(|| invalid("diga em `prompt` o pedido da tarefa"))?,
            },
        }))
    }

    /// O alvo numa frase, com o começo do pedido.
    pub(super) fn schedule_what(&self, projects: &[Project], target: &ScheduleTarget) -> Result<String> {
        let project = |id: &Uuid| projects.iter().find(|p| p.id == *id).map_or("um projeto que saiu do cadastro", |p| p.name.as_str());
        Ok(match target {
            ScheduleTarget::Bot { bot_id, prompt } => match self.bot(*bot_id) {
                Ok(bot) => format!("pedido ao bot {}{}", bot.name, asked(prompt)),
                Err(ManagerError::BotNotFound(_)) => "pedido a um bot que foi apagado".to_owned(),
                Err(e) => return Err(e),
            },
            ScheduleTarget::Task { project_id, preset_id, prompt } => {
                let preset = match preset_id {
                    Some(id) => self.presets()?.into_iter().find(|p| p.id == *id).map(|p| format!(" com o agent {}", p.name)),
                    None => None,
                };
                format!("tarefa em {}{}{}", project(project_id), preset.unwrap_or_default(), asked(prompt))
            }
            ScheduleTarget::Workflow { project_id, workflow, .. } => format!("workflow {workflow} em {}", project(project_id)),
        })
    }

    /// Executa as mudanças deste arquivo que não esperam o daemon.
    pub(super) fn execute_operation(&self, conversation: &Task, tool: &str, arguments: &Value, approved: bool) -> Result<String> {
        let uuid = |field: &str| arguments[field].as_str().and_then(|id| id.parse::<Uuid>().ok()).ok_or_else(|| invalid(format!("pedido sem `{field}`")));
        let origin = WorkflowOrigin::Assistant(conversation.id, shown_access(arguments));
        // Quem pediu quer saber como acabou: a conversa já fica esperando (ADR 0107). Sem vaga para outra espera, diz onde olhar.
        let wait = |id: Uuid| match self.watch(conversation.id, &id.to_string(), None) {
            Ok(Watching::Waiting(_)) => "o fim chega a esta conversa sozinho: conte ao usuário que começou e encerre o turno".to_owned(),
            Ok(Watching::Already(item)) => format!("já acabou: {}", item.text()),
            Err(e) => format!("acompanhe pelo id, porque o fim não vai chegar sozinho: {e}"),
        };
        let started = |run: &WorkflowRun| json!({ "run": run.id, "workflow": run.label(), "status": run.status, "next": wait(run.id) });
        Ok(compact(&match tool {
            "workflow_run" => {
                let inputs = serde_json::from_value(arguments["inputs"].clone()).map_err(|_| invalid("entradas fora do formato"))?;
                started(&self.run_workflow(WorkflowRequest::new(uuid("project")?, required(arguments, "workflow")?, inputs, origin))?)
            }
            "workflow_control" if arguments["action"] == "resume" => started(&self.resume_workflow_run(uuid("id")?, origin)?),
            "workflow_control" => {
                let run = self.cancel_workflow_run(uuid("id")?)?;
                json!({ "run": run.id, "status": run.status })
            }
            "question_answer" => {
                let number = arguments["number"].as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| invalid("pedido sem a pergunta"))?;
                let answer = QuestionAnswer { option: text(arguments, "option").map(str::to_owned), text: text(arguments, "text").map(str::to_owned) };
                let options = crate::MessageOptions { author: Some(self.message_author(conversation, approved)), ..Default::default() };
                let task = self.answer_question_with(uuid("id")?, number, &answer, options)?;
                json!({ "id": task.id, "status": task.status, "answered": number })
            }
            "schedule_save" => {
                let read = |field: &str| serde_json::from_value::<ScheduleInput>(arguments[field].clone()).map_err(|e| invalid(format!("agendamento fora do formato: {e}")));
                let saved = match arguments["schedule"].is_string() {
                    true => self.save_seen_schedule(uuid("schedule")?, read("input")?, &read("before")?)?,
                    false => self.save_schedule(None, read("input")?)?,
                };
                json!({ "id": saved.id, "name": saved.name, "enabled": saved.enabled, "next_run": saved.next_run })
            }
            "preference_save" => {
                let line = required(arguments, "text")?;
                let saved = match arguments["preference"].is_string() {
                    true => self.edit_preference(uuid("preference")?, line, None, text(arguments, "before"))?,
                    false => {
                        let owner = match arguments["project"].is_string() {
                            true => RuleOwner::Project { id: uuid("project")? },
                            false if arguments["only_assistant"] == true => RuleOwner::Assistant,
                            false => RuleOwner::Everywhere,
                        };
                        self.add_rule(PreferenceInput { text: line.to_owned(), owner, ..Default::default() }, PreferenceSource::Assistant)?
                    }
                };
                json!({ "preference": saved.id, "text": saved.text, "note": "vale para as tarefas novas; as que já existem ficam como estão" })
            }
            "preference_remove" => {
                let id = uuid("preference")?;
                self.remove_preference(id, text(arguments, "text"))?;
                json!({ "preference": id, "deleted": true })
            }
            "schedule_control" => {
                let schedule = self.schedule(uuid("id")?)?;
                match required(arguments, "action")? {
                    "run" => match self.run_schedule_now(schedule.id)? {
                        Opened::Workflow(run) => started(&run),
                        Opened::Task(task) => json!({ "task": task.id, "status": task.status, "next": wait(task.id) }),
                    },
                    "delete" => {
                        self.delete_schedule(schedule.id)?;
                        json!({ "id": schedule.id, "deleted": true })
                    }
                    action => {
                        let input = ScheduleInput { enabled: Some(action == "on"), ..schedule.input() };
                        let saved = self.save_schedule(Some(schedule.id), input)?;
                        json!({ "id": saved.id, "name": saved.name, "enabled": saved.enabled, "next_run": saved.next_run })
                    }
                }
            }
            other => return Err(invalid(format!("ferramenta desconhecida: {other}"))),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn when(arguments: Value) -> Result<Option<Recurrence>> {
        recurrence(&arguments, "2026-12-31T12:00:00Z".parse().unwrap())
    }

    #[test]
    fn a_recorrencia_sai_dos_argumentos_e_diz_o_que_falta() {
        assert_eq!(when(json!({ "name": "x" })).unwrap(), None);
        let weekly = when(json!({ "every": "daily", "time": "9:00", "weekdays": ["Segunda", "sáb", "3"] })).unwrap().unwrap();
        assert_eq!(weekly, Recurrence::Daily { time: "09:00".into(), weekdays: vec![1, 3, 6] });
        assert_eq!(weekly.text(), "seg, qua, sáb às 09:00");
        assert_eq!(when(json!({ "every": "interval", "minutes": 30 })).unwrap(), Some(Recurrence::Interval { minutes: 30 }));
        assert_eq!(when(json!({ "every": "monthly", "day": 5, "time": "18:30" })).unwrap(), Some(Recurrence::Monthly { day: 5, time: "18:30".into() }));
        let later = Recurrence::Once { at: "2026-12-31T14:00:00Z".parse().unwrap() };
        assert_eq!(when(json!({ "every": "once", "at": "+2h" })).unwrap(), Some(later));
        for (wrong, says) in [
            (json!({ "time": "09:00" }), "every"),
            (json!({ "every": "daily" }), "time"),
            (json!({ "every": "daily", "time": "09:00", "weekdays": ["feriado"] }), "feriado"),
            (json!({ "every": "interval" }), "minutes"),
            (json!({ "every": "interval", "minutes": 5 }), "15 minutos"),
            (json!({ "every": "once", "at": "amanhã" }), "AAAA-MM-DDTHH:MM"),
            (json!({ "every": "semana" }), "once, interval"),
        ] {
            let error = when(wrong.clone()).unwrap_err().to_string();
            assert!(error.contains(says), "{wrong}: {error}");
        }
    }

    #[test]
    fn a_data_vale_na_hora_do_computador_ou_a_partir_de_agora() {
        let now: DateTime<Utc> = "2026-12-31T12:00:00Z".parse().unwrap();
        assert_eq!(moment("+90m", now).unwrap() - now, chrono::Duration::minutes(90));
        assert_eq!(moment("+1d", now).unwrap() - now, chrono::Duration::days(1));
        assert_eq!(moment("2027-01-05T09:00:00-03:00", now).unwrap(), "2027-01-05T12:00:00Z".parse::<DateTime<Utc>>().unwrap());
        let local = moment("2027-01-05T09:00", now).unwrap().with_timezone(&Local);
        assert_eq!(local.format("%Y-%m-%d %H:%M").to_string(), "2027-01-05 09:00");
        for wrong in ["+", "+h", "+2x", "+é", "05/01", ""] {
            assert!(moment(wrong, now).is_err(), "{wrong}");
        }
    }
}
