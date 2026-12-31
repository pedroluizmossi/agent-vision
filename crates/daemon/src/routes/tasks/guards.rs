//! Quem pode gravar cada chave de `meta` e até onde um plugin cria ou continua tarefas.

use axum::response::Response;
use uuid::Uuid;

use crate::AppState;
use crate::routes::blocking;
use crate::scopes::{Caller, forbidden};

/// Se o namespace de `meta` é de um plugin instalado: um token externo não grava nele (o plugin grava
/// só no dele, e o usuário, pelo token mestre, em todos). O namespace de um plugin é o id dele, que é
/// o nome da pasta: vale para todo plugin instalado, ligado ou não, para ninguém plantar chaves que
/// ele leria como suas ao ser ligado. O namespace já passou pela regra das chaves de `meta`
/// (`[a-z0-9_-]`, sem ponto nem barra); fora dela a resposta é `false`, e a consulta não sai da pasta.
pub(crate) fn reserved_namespace(state: &AppState, namespace: &str) -> bool {
    // Esta checagem pode rodar antes de o core validar a chave: confere os caracteres aqui também.
    let plain = !namespace.is_empty()
        && namespace.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'));
    plain && state.plugins.dir().is_some_and(|dir| dir.join(namespace).join("plugin.toml").is_file())
}

/// Namespaces de `meta` que só o daemon (e o token mestre) grava: a origem das execuções de bots e agendamentos, o passo
/// de workflow que a tarefa executa (e a worktree cujo diff ela lê), e o papel, o nível e a origem das conversas do
/// assistente (ADR 0039), que é o que dá a uma tarefa o poder de mudar o agent-vision. O papel da orquestração direta (ADR
/// 0076) entra pelo mesmo motivo: tirá-lo soltaria a conversa antes de o usuário aprovar o plano. `continuous` é a origem que o
/// trabalho contínuo gravava (ADR 0045, revogada): nada mais a escreve, mas as tarefas antigas ainda a têm.
const DAEMON_META_NAMESPACES: [&str; 6] =
    ["bot", "schedule", "continuous", "workflow-run", av_core::assistant::META_NAMESPACE, av_core::direct::META_NAMESPACE];

/// Confere se `caller` pode gravar estas chaves de `meta`: o plugin só no próprio namespace (menos a
/// marca de origem, [`ORIGIN_KEY`], que é do daemon), o token externo fora dos namespaces de plugins, o
/// mestre em todos. As outras regras da chave (formato, tamanho) ficam com o core.
/// Devolve a recusa (403) da primeira chave proibida, se houver.
pub(super) fn check_meta_keys<'a>(state: &AppState, caller: &Caller, keys: impl IntoIterator<Item = &'a String>) -> Option<Response> {
    let origin = origin_meta(caller).map(|(key, _)| key);
    keys.into_iter()
        .find(|key| {
            let namespace = av_core::meta_namespace(key);
            match caller {
                Caller::Master => false,
                // `bot.*` e `schedule.*` dizem quem abriu a tarefa e quem a alcança pelo terminal (ADR 0034):
                // fora do token mestre, só o daemon grava, mesmo um plugin cujo id fosse `bot`.
                _ if DAEMON_META_NAMESPACES.contains(&namespace) => true,
                Caller::Plugin { .. } => caller.meta_namespace() != Some(namespace) || origin.as_ref() == Some(*key),
                Caller::External { .. } => reserved_namespace(state, namespace),
            }
        })
        .map(|key| forbidden_meta(key))
}

/// Sufixo da chave de `meta` que marca a tarefa criada (ou reenviada) por um plugin: `<id>.by = "plugin"`,
/// no namespace dele. Só o daemon grava essa chave; o plugin não a muda nem apaga.
pub(crate) const ORIGIN_KEY: &str = "by";

/// A marca de origem que o daemon põe nas tarefas de um plugin.
pub(crate) fn origin_meta(caller: &Caller) -> Option<(String, String)> {
    match caller {
        Caller::Plugin { id, .. } => Some((format!("{id}.{ORIGIN_KEY}"), "plugin".to_owned())),
        _ => None,
    }
}

/// O teto das tarefas que um plugin cria ou continua (decisão 0011): a autonomia não passa da aprovada
/// (`max_autonomy`) e a pasta fica dentro de um projeto cadastrado. Vale no envio, no reenvio, na
/// mensagem que continua uma tarefa, no modelo e na sessão continuada. Para as outras identidades,
/// nada muda. Devolve a recusa (403).
pub(crate) async fn plugin_task_limits(s: &AppState, caller: &Caller, autonomy: av_core::Autonomy, cwd: &str) -> Option<Response> {
    let Caller::Plugin { id, max_autonomy, .. } = caller else { return None };
    if autonomy > *max_autonomy {
        return Some(forbidden(&format!(
            "o plugin {id} só cria ou continua tarefas com autonomia até {} (pedida: {})",
            autonomy_name(*max_autonomy),
            autonomy_name(autonomy)
        )));
    }
    let dir = cwd.to_owned();
    if !blocking(&s.manager, move |m| Ok(inside_project(m, &dir))).await.unwrap_or(false) {
        return Some(forbidden(&format!("o plugin {id} só cria ou continua tarefas dentro de um projeto cadastrado")));
    }
    None
}

fn autonomy_name(autonomy: av_core::Autonomy) -> &'static str {
    match autonomy {
        av_core::Autonomy::ReadOnly => "read_only",
        av_core::Autonomy::Full => "full",
    }
}

/// `cwd` (caminho absoluto, seguido até o fim) fica dentro de um projeto cadastrado?
fn inside_project(manager: &av_core::Manager, cwd: &str) -> bool {
    let path = std::path::Path::new(cwd);
    let Ok(cwd) = path.canonicalize().map_err(|_| ()).and_then(|p| if path.is_absolute() { Ok(p) } else { Err(()) }) else {
        return false;
    };
    manager.projects().is_ok_and(|projects| {
        projects
            .iter()
            .filter_map(|p| std::path::Path::new(&p.path).canonicalize().ok())
            .any(|root| cwd.starts_with(root))
    })
}

/// Para as rotas que continuam uma tarefa existente (`/retry`, `/messages`): o teto do plugin vale para
/// a tarefa como ela está. Tarefa que não existe segue para o handler, que responde 404.
///
/// A conversa do assistente (ADR 0039) só é continuada pelo token mestre: quem fala com ela dirige um agent que
/// muda o agent-vision, então um token com `tasks:write` não manda mensagem, não reenvia nem fura a fila dela. A orquestração
/// direta (ADR 0076) segue a mesma regra: a autonomia dela sobe com a aprovação, e não com o teto de quem escreve.
pub(super) async fn plugin_limits_for_task(s: &AppState, caller: &Caller, id: Uuid) -> Option<Response> {
    if caller.is_master() {
        return None;
    }
    let task = blocking(&s.manager, move |m| m.get_task(id)).await.ok()?;
    if av_core::Manager::uses_assistant_tools(&task) {
        return Some(forbidden("a conversa do assistente só é continuada pelo token mestre"));
    }
    if av_core::direct::is_direct(&task) {
        return Some(forbidden("a orquestração direta só é continuada pelo token mestre"));
    }
    if !matches!(caller, Caller::Plugin { .. }) {
        return None;
    }
    plugin_task_limits(s, caller, task.spec.autonomy, &task.spec.cwd).await
}

fn forbidden_meta(key: &str) -> Response {
    forbidden(&format!("sem permissão para gravar a chave de meta \"{key}\""))
}
