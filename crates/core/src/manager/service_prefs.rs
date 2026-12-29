//! O que cada projeto guarda sobre os serviços (ADR 0082): quais mostrar nele e se as conversas dele cadastram.
//!
//! Regras:
//!
//! - **O projeto de um serviço é a pasta onde ele roda, e não quem o alcança.** Qualquer conversa e qualquer tela operam
//!   qualquer serviço; `shown` só escolhe o que aparece, e nunca impede.
//! - `shown` ausente é sem escolha: aparece tudo. Lista vazia é uma escolha: não aparece nenhum.
//! - Só o token mestre grava: `create` deixa uma conversa gravar um comando que roda fora de sandbox. Não mora em
//!   `ProjectDefaults`: tokens `projects:write`, plugins e bundles mexem ali.
//! - Toda gravação publica [`BusMessage::ServicesChanged`]: o app grava a escolha inteira, e uma cópia velha apagaria a mudança.
//! - **Só cadastra o que o usuário pediu** ([`Task::asked_by_user`]): num turno aberto por agendamento, plugin, token de API ou aviso
//!   do daemon, a conversa propõe. O padrão da marca é não, e uma origem nova já nasce sem poder.
//! - É lido a cada chamada. O serviço apagado e o projeto removido saem da leitura.

use std::collections::BTreeMap;

use uuid::Uuid;

use crate::model::{BusMessage, Project, ServiceConfig, ServicePrefs, Task};

use super::hub::find_by_name;
use super::{Manager, ManagerError, Result};

const KEY: &str = "service_prefs";

impl Manager {
    /// O que os projetos escolheram; quem não escolheu nada não aparece, e vale [`ServicePrefs::default`].
    pub fn service_prefs(&self) -> Result<BTreeMap<Uuid, ServicePrefs>> {
        let projects: Vec<Uuid> = self.projects()?.into_iter().map(|p| p.id).collect();
        let services: Vec<Uuid> = self.services(None)?.into_iter().map(|s| s.id).collect();
        let mut saved: BTreeMap<Uuid, ServicePrefs> = self.load_setting(KEY)?;
        saved.retain(|id, _| projects.contains(id));
        for prefs in saved.values_mut() {
            if let Some(shown) = &mut prefs.shown {
                shown.retain(|id| services.contains(id));
            }
        }
        Ok(saved)
    }

    /// Troca a escolha do projeto. Devolve a de todos.
    pub fn set_service_prefs(&self, project: Uuid, mut prefs: ServicePrefs) -> Result<BTreeMap<Uuid, ServicePrefs>> {
        self.project_path(project)?;
        if let Some(shown) = &mut prefs.shown {
            shown.sort_unstable();
            shown.dedup();
            for id in shown.iter() {
                self.service(*id)?;
            }
        }
        // A escolha de todos é um valor só: a trava é a mesma para qualquer projeto.
        let _claim = self.inner.claims.lock(Uuid::nil());
        let mut saved = self.service_prefs()?;
        if prefs == ServicePrefs::default() {
            saved.remove(&project);
        } else {
            saved.insert(project, prefs);
        }
        self.save_setting(KEY, &saved)?;
        self.publish(BusMessage::ServicesChanged);
        Ok(saved)
    }

    /// O serviço recém-cadastrado aparece no projeto que o cadastrou, mesmo com uma escolha gravada.
    pub fn show_service(&self, project: Uuid, service: Uuid) -> Result<()> {
        let _claim = self.inner.claims.lock(Uuid::nil());
        let mut saved = self.service_prefs()?;
        if let Some(shown) = saved.get_mut(&project).and_then(|p| p.shown.as_mut())
            && !shown.contains(&service)
        {
            shown.push(service);
            self.save_setting(KEY, &saved)?;
            // O aviso do cadastro saiu antes desta gravação: quem já releu ficou com a escolha velha.
            self.publish(BusMessage::ServicesChanged);
        }
        Ok(())
    }

    /// A conversa recebe `service_add`: aquela em que o usuário pode falar. Subtarefa, revisão, passo de workflow, bot e tarefa
    /// pedida por um terminal nunca. Receber não basta: cada cadastro confere o turno ([`Manager::check_adds_services`]), porque a
    /// lista de ferramentas da CLI fica aberta entre os turnos.
    pub fn adds_services(&self, task: &Task) -> bool {
        task.parent_id.is_none()
            && task.spec.review_of.is_none()
            && task.spec.chat_kind.is_panel()
            && task.terminal.is_none()
            && !["bot.id", super::workflows::META_RUN].iter().any(|key| task.meta.contains_key(*key))
            && !self.awaiting_plan(task)
    }

    /// Confere, na hora do cadastro, que a conversa pode e que o usuário pediu o que o agent está respondendo.
    pub fn check_adds_services(&self, task: Uuid) -> Result<()> {
        let task = self.get_task(task)?;
        if !self.adds_services(&task) {
            return Err(ManagerError::Invalid("só a conversa que fala com o usuário cadastra: proponha com `service_propose`".into()));
        }
        if !task.asked_by_user {
            return Err(ManagerError::Invalid(
                "o usuário não pediu o que você está respondendo agora (veio de um agendamento, de um plugin, de um token de API ou de um \
                 aviso automático): proponha com `service_propose`, e ele salva"
                    .into(),
            ));
        }
        Ok(())
    }

    /// O projeto que `wanted` nomeia: o nome, o começo do id ou uma pasta dentro dele.
    pub fn service_project(&self, wanted: &str) -> Result<Project> {
        let projects = self.projects()?;
        if crate::paths::is_absolute(wanted)
            && let Some(project) = super::projects::project_of(&projects, wanted)
        {
            return Ok(project.clone());
        }
        find_by_name(&projects, wanted, |p| (p.name.as_str(), p.id)).cloned().map_err(|why| {
            let names: Vec<&str> = projects.iter().map(|p| p.name.as_str()).collect();
            ManagerError::Invalid(format!(
                "o projeto `{}` {why}; os cadastrados são: {}",
                crate::assistant::clip(wanted, 80),
                crate::assistant::clip(&names.join(", "), 1_500)
            ))
        })
    }

    /// Todos os serviços com o projeto de cada um: os de `first` primeiro, e os outros na ordem dos projetos.
    pub fn services_from(&self, first: Uuid) -> Result<Vec<(ServiceConfig, Project)>> {
        let mut projects = self.projects()?;
        projects.sort_by_key(|p| p.id != first);
        let mut all = self.services(None)?;
        let mut out = Vec::with_capacity(all.len());
        for project in projects {
            out.extend(all.extract_if(.., |s| s.project_id == project.id).map(|s| (s, project.clone())));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ServiceInput;

    #[test]
    fn a_escolha_e_por_projeto_e_acompanha_o_cadastro() {
        let dir = tempfile::tempdir().unwrap();
        let mgr = Manager::with_limits(crate::Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let [app, api] = ["app", "api"].map(|name| {
            let path = dir.path().join(name);
            std::fs::create_dir(&path).unwrap();
            mgr.add_project(path.to_str().unwrap(), Some(name.into())).unwrap().id
        });
        let add = |project, name: &str| mgr.create_service(project, ServiceInput { name: name.into(), command: "x".into(), ..Default::default() }).unwrap().id;
        let (web, rest) = (add(app, "Web"), add(api, "Rest"));
        let names = |first| mgr.services_from(first).unwrap().into_iter().map(|(s, p)| (s.input.name, p.name)).collect::<Vec<_>>();
        assert_eq!(names(api)[0], ("Rest".to_owned(), "api".to_owned()));
        assert_eq!(names(app)[0].0, "Web");

        assert!(mgr.service_prefs().unwrap().is_empty() && ServicePrefs::default().create);
        // Um projeto mostra o serviço de outro, e a escolha dele não mexe na dos outros.
        mgr.set_service_prefs(app, ServicePrefs { shown: Some(vec![rest, web, rest]), create: true }).unwrap();
        mgr.set_service_prefs(api, ServicePrefs { shown: None, create: false }).unwrap();
        let saved = mgr.service_prefs().unwrap();
        assert_eq!((saved[&app].shown.as_ref().unwrap().len(), saved[&api].create), (2, false));

        // O que nasce numa conversa do projeto entra na escolha dele; o apagado sai.
        let new = add(api, "Novo");
        let mut bus = mgr.subscribe();
        mgr.show_service(app, new).unwrap();
        assert!(matches!(bus.try_recv(), Ok(BusMessage::ServicesChanged)));
        mgr.show_service(api, new).unwrap();
        assert!(bus.try_recv().is_err(), "sem escolha gravada, nada mudou");
        mgr.delete_service(rest).unwrap();
        let saved = mgr.service_prefs().unwrap();
        let mut want = vec![web, new];
        want.sort_unstable();
        let mut shown = saved[&app].shown.clone().unwrap();
        shown.sort_unstable();
        assert_eq!((shown, saved[&api].shown.clone()), (want, None));

        // De volta ao padrão, a linha some.
        assert!(!mgr.set_service_prefs(api, ServicePrefs::default()).unwrap().contains_key(&api));
        assert!(mgr.set_service_prefs(Uuid::nil(), ServicePrefs::default()).is_err());
        assert!(mgr.set_service_prefs(app, ServicePrefs { shown: Some(vec![rest]), create: true }).is_err());

        let folder = mgr.project_path(api).unwrap().join("src");
        assert_eq!(mgr.service_project("API").unwrap().id, api);
        assert_eq!(mgr.service_project(folder.to_str().unwrap()).unwrap().id, api);
        assert!(mgr.service_project("nada").unwrap_err().to_string().contains("api, app"));
    }

    #[test]
    fn so_a_conversa_em_que_o_usuario_fala_cadastra() {
        let mgr = Manager::with_limits(crate::Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let task: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "x", "cwd": "/", "status": "running",
            "created_at": "2026-12-29T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
        }))
        .unwrap();
        assert!(mgr.adds_services(&task));
        assert!(!mgr.adds_services(&Task { parent_id: Some(Uuid::new_v4()), ..task.clone() }));
        let mut review = task.clone();
        review.spec.review_of = Some(Uuid::new_v4());
        assert!(!mgr.adds_services(&review));
        for key in ["bot.id", super::super::workflows::META_RUN] {
            let mut run = task.clone();
            run.meta.insert(key.into(), "x".into());
            assert!(!mgr.adds_services(&run), "{key}");
        }
    }
}
