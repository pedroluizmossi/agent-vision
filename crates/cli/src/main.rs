//! `av`: CLI do agent-vision. Fala com o daemon pela API; `av daemon` sobe o próprio daemon.

mod agy_hub;
mod args;
mod autostart;
mod client;
#[cfg(test)]
mod docs;
mod machine;
mod mcp;
mod mode;
mod plugin;
mod plugin_new;
mod remote;
mod render;
mod session_hook;
mod update;
mod watch;
mod workflow;

use std::process::ExitCode;

use anyhow::{Context, bail};
use av_core::{AgentKind, Autonomy, TaskSpec, TaskStatus};
use av_daemon::logging::read::Filter;
use clap::{Parser, Subcommand};

use crate::client::{Client, TaskQuery};
use crate::render::color;

#[derive(Parser)]
#[command(name = "av", version, about = "Orquestrador de agents de IA (Claude Code, Codex, Oh My Pi, Antigravity)")]
struct Cli {
    /// Endereço do daemon.
    #[arg(long, global = true, env = "AV_ADDR", default_value = av_daemon::DEFAULT_ADDR)]
    addr: String,

    /// Saída em JSON para scripts (run, ps, show, wait, tree, diff, logs, kill, start, rm, send, answer, retry, merge,
    /// discard, watch, usage, doctor, agents, presets, models, projects, clone, fetch, pause, resume, prune, search, pin, unpin, note, label, comment, source-state, config
    /// import, favorites, bot, schedule, workflow, machine, remote, plugin).
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(hide = true)]
    SessionHook {
        agent: AgentKind,
        event: session_hook::Event,
        db: std::path::PathBuf,
    },
    /// A ponte da sessão viva do Antigravity, que o daemon abre por tarefa (`agy_hub`).
    #[command(hide = true)]
    AgyHub(agy_hub::Options),
    /// Sobe o daemon em primeiro plano. Com `stop`, `status` ou `restart`, cuida do daemon que já roda; com `logs`, mostra o log dele.
    #[command(args_conflicts_with_subcommands = true)]
    Daemon {
        /// Para o daemon quando a entrada padrão fecha: quem o sobe como processo filho e segura a
        /// entrada faz ele terminar junto; um daemon assim recusa `av daemon stop`.
        #[arg(long)]
        exit_on_eof: bool,
        #[command(subcommand)]
        action: Option<DaemonAction>,
    },
    /// Atualiza o `av` para a versão mais recente, conferindo a assinatura. O app desktop se atualiza por ele mesmo.
    Update {
        /// Só diz se há versão nova, sem baixar nada.
        #[arg(long)]
        check: bool,
        /// Reinicia o daemon depois, para ele também ficar na versão nova. Encerra as tarefas em andamento.
        #[arg(long, conflicts_with = "check")]
        restart: bool,
        /// Passa a seguir este canal antes de procurar. A escolha fica guardada e vale também para o app e o daemon.
        #[arg(long)]
        channel: Option<update::Channel>,
    },
    /// Lista as CLIs de agents suportadas e se estão instaladas.
    Agents,
    /// Delega uma tarefa a um agent.
    Run {
        /// claude, codex, omp, agy ou o nome de um preset (veja `av presets`). Com --mode, a CLI (no
        /// coordinated, também o nome do preset Tech lead).
        agent: String,
        /// Instruções para o agent.
        #[arg(required = true, num_args = 1..)]
        prompt: Vec<String>,
        /// Diretório de trabalho.
        #[arg(short = 'C', long, default_value = ".")]
        cwd: String,
        /// Função atribuída ao agent (ex.: revisor, implementador).
        #[arg(short, long)]
        role: Option<String>,
        /// Modelo da CLI (veja `av models`). Padrão: o do preset, ou o seu modelo padrão para a CLI.
        #[arg(short, long)]
        model: Option<String>,
        /// Conta do Claude Code (ex.: claude-work). Padrão: a do projeto da pasta, ou a sua conta padrão.
        #[arg(long, value_name = "CONTA")]
        account: Option<String>,
        /// Esforço de raciocínio (low, medium, high...; veja `av models`).
        #[arg(short, long)]
        effort: Option<String>,
        /// full (edita e roda comandos) ou read-only (só lê, sem rodar comandos). Padrão: a do preset, ou full.
        #[arg(short, long)]
        autonomy: Option<Autonomy>,
        /// Roda numa worktree e branch próprias (`av/<id>`), sem tocar na pasta do projeto.
        #[arg(short, long)]
        worktree: bool,
        /// Como trabalhar: direct (na pasta), review (worktree e revisão ao concluir) ou coordinated
        /// (o Tech lead divide e delega). Sem ele, valem só as outras opções.
        #[arg(long, value_enum, value_name = "MODO", hide_possible_values = true)]
        mode: Option<mode::Mode>,
        /// Acompanha a saída até a tarefa terminar.
        #[arg(short, long, conflicts_with = "also")]
        follow: bool,
        /// Só começa quando esta tarefa (id ou prefixo) terminar com sucesso.
        #[arg(long, value_name = "ID")]
        after: Option<String>,
        /// Agenda no horário local: "2026-11-25 22:00", ou só "22:00" (hoje, ou amanhã se já passou).
        #[arg(long, value_name = "HORÁRIO")]
        at: Option<String>,
        /// Repete todo dia no mesmo horário (exige --at).
        #[arg(long, requires = "at")]
        daily: bool,
        /// Tempo máximo de cada turno: "90s", "30m" ou "2h"; passado, a CLI é encerrada.
        #[arg(long, value_name = "TEMPO", value_parser = args::parse_duration)]
        timeout: Option<u32>,
        /// Manda o mesmo pedido também para estas CLIs (ex.: codex,omp); todas rodam em worktree.
        #[arg(long, value_delimiter = ',', value_name = "AGENTS")]
        also: Vec<AgentKind>,
    },
    /// Lista os presets (agents pré-configurados) que dá para usar em `av run`.
    Presets,
    /// Lista os projetos cadastrados, com estado de pausa.
    Projects,
    /// Clona um repositório e cadastra a pasta como projeto. Usa o login do git ou o do provedor do endereço, nesta máquina.
    Clone {
        /// Endereço https ou ssh (ex.: https://github.com/dono/repo.git, git@github.com:dono/repo.git).
        url: String,
        /// Nome da pasta e do projeto. Padrão: o do repositório.
        #[arg(long)]
        name: Option<String>,
        /// Branch em que a pasta começa. Padrão: a do repositório.
        #[arg(short, long)]
        branch: Option<String>,
        /// Baixa só os commits recentes (repositório grande).
        #[arg(long)]
        recent: bool,
        /// Pasta onde criar a do projeto. Padrão: a de `AV_PROJECTS`.
        #[arg(long, value_name = "PASTA")]
        into: Option<std::path::PathBuf>,
    },
    /// Busca do remoto as novidades de um projeto clonado pelo agent-vision. Nunca mexe em trabalho local.
    Fetch {
        /// Projeto (nome, id ou pasta). Padrão: o da pasta atual.
        #[arg(default_value = ".")]
        project: String,
    },
    /// Mostra o desfecho das entregas planejadas de um projeto, por agent e modelo: entregues, aceitas,
    /// de primeira, devolvidas, suíte na primeira rodada, revisões aprovadas e custo por aceita.
    Deliveries {
        /// Nome, pasta, prefixo do id ou `.` (o projeto da pasta atual).
        #[arg(default_value = ".")]
        project: String,
        /// Tamanho do período, em dias.
        #[arg(long, default_value_t = 30)]
        days: u32,
    },
    /// Confere o que não está bem e o que resolve: CLIs e logins, serviços, plugins e tarefas que falharam. Sai com 1 se há
    /// algum erro; aviso não muda o código de saída.
    Doctor,
    /// Diagnóstico de plugins e ferramentas para mandar junto de um relato de problema, sem nomes de projeto, conexão ou
    /// endereço da empresa.
    Diagnostics {
        #[command(subcommand)]
        command: DiagnosticsCommand,
    },
    /// Pausa um projeto: tarefas novas esperam na fila até retomar. Aceita nome, pasta, prefixo do id
    /// ou `.` (o projeto da pasta atual).
    Pause {
        /// Nome, pasta, prefixo do id ou `.` (o projeto da pasta atual).
        project: String,
    },
    /// Retoma um projeto pausado.
    Resume {
        /// Nome, pasta, prefixo do id ou `.` (o projeto da pasta atual).
        project: String,
    },
    /// Lista tarefas.
    Ps {
        /// Inclui tarefas finalizadas.
        #[arg(short, long)]
        all: bool,
        /// Quantas tarefas mostrar.
        #[arg(short = 'n', long, default_value_t = 30)]
        limit: usize,
        /// Só as tarefas com esta etiqueta.
        #[arg(short, long, value_parser = args::parse_label)]
        label: Option<String>,
        /// Só as tarefas deste projeto (nome, pasta, prefixo do id ou `.`, o da pasta atual).
        #[arg(short, long)]
        project: Option<String>,
        /// Só as tarefas deste agent: claude, codex, omp ou agy.
        #[arg(long)]
        agent: Option<AgentKind>,
        /// Só as tarefas neste status, inclusive as encerradas (dispensa --all): queued, running, waiting,
        /// blocked, review, completed, failed ou cancelled.
        #[arg(short, long, value_parser = args::parse_status)]
        status: Option<TaskStatus>,
        /// Imprime em CSV (para planilhas) em vez da tabela.
        #[arg(long, conflicts_with = "json")]
        csv: bool,
        /// Separador do CSV: `,` (padrão) ou `;` (com vírgula decimal, para o Excel em português).
        #[arg(long, default_value = ",", requires = "csv", value_parser = ["," , ";"])]
        sep: String,
    },
    /// Acompanha ao vivo as tarefas ativas (ou as recentes com -a). Sai com Ctrl+C.
    ///
    /// Num terminal, redesenha uma tabela; com a saída redirecionada, imprime uma linha por
    /// mudança de status; com --json, uma tarefa em JSON por linha a cada atualização. Se o
    /// daemon cair, espera ele voltar e recarrega as tarefas.
    Watch {
        /// Inclui as tarefas finalizadas (as mais recentes).
        #[arg(short, long)]
        all: bool,
        /// Quantas tarefas mostrar.
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: usize,
    },
    /// Custo, tarefas, falhas e tempo dos últimos dias, agrupados por projeto, agent ou modelo.
    Usage {
        /// Quantos dias, contando hoje.
        #[arg(short, long, default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..=366))]
        days: u32,
        /// Como agrupar as linhas.
        #[arg(long, value_enum, default_value_t = render::UsageBy::Project)]
        by: render::UsageBy,
        /// Exporta observações e tentativas do histórico em CSV, para planilhas.
        #[arg(long, conflicts_with_all = ["by", "json"])]
        csv: bool,
        /// Separador do CSV: `,` (decimal com ponto) ou `;` (decimal com vírgula, Excel em pt-BR).
        #[arg(long, requires = "csv", default_value_t = ',', value_parser = csv_separator)]
        sep: char,
        /// Origem do uso.
        #[arg(long, default_value = "tasks", value_parser = ["tasks", "sessions", "all"])]
        source: String,
    },
    /// Bots (agents com missão, cadastrados no app): lista, pede e mostra as execuções.
    Bot {
        #[command(subcommand)]
        action: BotAction,
    },
    /// Agendamentos do app (de bots e de tarefas): lista, roda agora, liga e desliga.
    Schedule {
        #[command(subcommand)]
        action: ScheduleAction,
    },
    /// Workflows da biblioteca: lista, roda, mostra as execuções, cancela e retoma.
    Workflow {
        #[command(subcommand)]
        action: workflow::WorkflowAction,
    },
    /// Outras máquinas: convida um computador para este daemon, mostra como cada um está e remove; no outro, entra e sai.
    Machine {
        #[command(subcommand)]
        action: machine::MachineAction,
    },
    /// Manda tarefas a outras máquinas ligadas a este daemon e as acompanha daqui.
    Remote {
        #[command(subcommand)]
        command: remote::RemoteCommand,
    },
    /// Lista os modelos que a CLI de um agent aceita em `--model`.
    Models {
        /// claude, codex, omp ou agy.
        agent: AgentKind,
        /// Consulta a CLI de novo em vez de usar o catálogo guardado pelo daemon.
        #[arg(short, long)]
        refresh: bool,
        /// Conta do Claude Code de quem é o catálogo (ex.: claude-work). Padrão: a principal.
        #[arg(long, value_name = "CONTA")]
        account: Option<String>,
    },
    /// Mostra detalhes de uma tarefa.
    Show {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Espera tarefas terminarem; sai com 0 se todas concluíram, 1 se alguma falhou ou foi
    /// cancelada e 2 se o tempo acabou.
    Wait {
        /// Ids das tarefas (ou o começo deles).
        #[arg(required = true, num_args = 1..)]
        ids: Vec<String>,
        /// Desiste depois desse tempo ("90s", "30m", "2h").
        #[arg(long, value_name = "TEMPO", value_parser = args::parse_duration)]
        timeout: Option<u32>,
    },
    /// Mostra os eventos de uma tarefa.
    Logs {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Acompanha os eventos novos até a tarefa terminar.
        #[arg(short, long)]
        follow: bool,
        /// Só os eventos dos últimos "90s", "10m", "2h" ou "7d".
        #[arg(long, value_name = "TEMPO", value_parser = args::parse_since, conflicts_with = "follow")]
        since: Option<u32>,
        /// Só estes tipos: user, message, thinking, tool, error, result (separados por vírgula).
        #[arg(long, value_delimiter = ',', value_name = "TIPOS", value_parser = args::parse_event_kind, conflicts_with = "follow")]
        only: Vec<args::EventFilter>,
        /// Só os últimos N eventos (de 1 a 1000). Com --since ou --only, os últimos N dos que passam no filtro;
        /// com --follow, os últimos N e depois os novos.
        #[arg(short = 'n', long, value_name = "N", value_parser = args::parse_tail)]
        tail: Option<usize>,
    },
    /// Exporta a conversa de uma tarefa em Markdown.
    Export {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Grava num arquivo em vez de imprimir.
        #[arg(short, long)]
        output: Option<std::path::PathBuf>,
        /// Deixa de fora as chamadas de ferramenta e as saídas.
        #[arg(long)]
        no_tools: bool,
        /// Inclui o raciocínio que a CLI expõe.
        #[arg(long)]
        thinking: bool,
    },
    /// Apaga as tarefas encerradas há mais de N dias, com subtarefas, eventos e worktrees.
    Prune {
        /// Idade mínima, em dias, contada do fim da tarefa.
        #[arg(short, long, default_value_t = 30)]
        days: u32,
        /// Inclui as tarefas que ainda aguardam revisão (a worktree é descartada).
        #[arg(long)]
        include_review: bool,
        /// Só conta o que seria apagado.
        #[arg(short = 'n', long)]
        dry_run: bool,
    },
    /// Busca texto nos prompts, resultados e conversas das tarefas.
    Search {
        /// Texto a buscar.
        #[arg(required = true, num_args = 1..)]
        query: Vec<String>,
        /// Quantos resultados mostrar.
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: usize,
    },
    /// Mostra a árvore de delegação de uma tarefa (quem delegou o quê), com o custo total.
    Tree {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Mostra o diff da worktree de uma tarefa isolada contra o commit de onde ela partiu.
    Diff {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Só o resumo por arquivo.
        #[arg(long)]
        stat: bool,
        /// O diff inteiro em formato unificado, para `git apply` (ex.: `av diff 1f81 --patch > x.patch`).
        #[arg(long, conflicts_with = "stat")]
        patch: bool,
    },
    /// Mescla o trabalho da worktree da tarefa na branch de partida (ou na atual do projeto) e remove a worktree.
    Merge {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Joga fora a worktree e a branch de uma tarefa isolada.
    Discard {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Cancela uma tarefa em execução.
    Kill {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Faz uma tarefa na fila começar já (ignora horário, tarefa anterior, pausa e vaga).
    Start {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Apaga uma tarefa parada e todo o histórico dela.
    Rm {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Continua a conversa de uma tarefa parada (retoma a sessão do agent).
    Send {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// A nova instrução.
        #[arg(required = true, num_args = 1..)]
        message: Vec<String>,
        /// Acompanha a saída até a tarefa terminar.
        #[arg(short, long)]
        follow: bool,
    },
    /// Responde a uma pergunta que o agent deixou. Sem resposta, mostra as que estão abertas.
    Answer {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// A letra ou o texto de uma opção, ou uma resposta escrita.
        answer: Vec<String>,
        /// O número da pergunta, se houver mais de uma aberta.
        #[arg(short, long)]
        question: Option<u32>,
    },
    /// Reenvia uma tarefa com a mesma especificação.
    Retry {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Acompanha a saída até a tarefa terminar.
        #[arg(short, long)]
        follow: bool,
    },
    /// Fixa a tarefa: ela aparece primeiro na lateral do app.
    Pin {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Desafixa a tarefa.
    Unpin {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Mostra a anotação da tarefa; com texto, troca; com --clear, apaga.
    Note {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Novo texto da anotação.
        text: Vec<String>,
        /// Apaga a anotação.
        #[arg(long, conflicts_with = "text")]
        clear: bool,
    },
    /// Mostra as etiquetas; `+bug -refactor` adiciona e remove; nomes sem sinal substituem a lista.
    Label {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// `+nome` adiciona, `-nome` tira; nomes sem sinal substituem a lista.
        #[arg(allow_hyphen_values = true)]
        labels: Vec<String>,
        /// Tira todas as etiquetas.
        #[arg(long, conflicts_with = "labels")]
        clear: bool,
    },
    /// Comenta na issue ou work item de onde a tarefa saiu. Sem texto, manda o resultado,
    /// a branch e o custo da tarefa.
    Comment {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Texto do comentário.
        text: Vec<String>,
    },
    /// Mostra os estados da issue ou work item de onde a tarefa saiu (o atual com `*`); com um
    /// estado, muda o item para ele na origem.
    SourceState {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Estado novo: um dos que o comando lista sem este argumento.
        state: Option<String>,
    },
    /// Exporta ou importa presets, projetos, bots e outras configurações (para levar a outra máquina).
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Lista os prompts favoritos; `add` acrescenta e `rm <número>` tira.
    Favorites {
        #[command(subcommand)]
        action: Option<FavoritesAction>,
    },
    /// Lista as suas preferências, que vão em toda tarefa nova de qualquer agent; `add` acrescenta e `rm <número>` apaga.
    Preferences {
        #[command(subcommand)]
        action: Option<PreferencesAction>,
    },
    /// Token mestre da API do daemon (arquivo `token` ao lado do banco, modo 0600) e tokens com escopo,
    /// para sistemas externos.
    Token {
        #[command(subcommand)]
        action: TokenAction,
    },
    /// Servidor MCP das sessões do terminal: o Claude Code, o Codex, o Oh My Pi e o Antigravity abrem `av mcp` e recebem
    /// as conexões e skills marcadas para o terminal e as do projeto da pasta. `install` liga as CLIs.
    Mcp {
        #[command(subcommand)]
        action: Option<McpAction>,
    },
    /// Lista as conexões (servidores MCP que o daemon entrega às tarefas e ao terminal); `import` traz as
    /// configuradas no Claude Code, no Codex e no Oh My Pi.
    Connections {
        #[command(subcommand)]
        action: Option<ConnectionsAction>,
    },
    /// Lista as skills da biblioteca do daemon; `import` copia as das pastas de skills das CLIs.
    Skills {
        #[command(subcommand)]
        action: Option<SkillsAction>,
    },
    /// Plugins do daemon (listar, ligar com aprovação, desligar, logs e configuração) e, para quem escreve
    /// um plugin, conferir uma pasta.
    Plugin {
        #[command(subcommand)]
        action: plugin::PluginAction,
    },
}

#[derive(Subcommand)]
enum DiagnosticsCommand {
    /// Mostra o diagnóstico em JSON. Com `--output`, grava num arquivo novo.
    Export {
        /// Arquivo a criar.
        #[arg(short, long)]
        output: Option<std::path::PathBuf>,
    },
}

#[derive(Subcommand)]
enum BotAction {
    /// Lista os bots: estado, execuções rodando, a última execução e o próximo agendamento.
    Ls,
    /// Pede ao bot: abre uma execução (uma tarefa comum, com a missão e os vínculos do bot) e mostra o id. Vale
    /// mesmo com o bot pausado.
    Run {
        /// Nome do bot ou prefixo do id.
        bot: String,
        /// O pedido. Vazio: o bot cumpre a missão dele.
        prompt: Vec<String>,
        /// Roda neste projeto (nome, pasta, prefixo do id ou `.`). Padrão: o projeto da casa do bot.
        #[arg(short, long)]
        project: Option<String>,
        /// Acompanha a saída até a execução terminar, como `av run --follow`.
        #[arg(short, long, visible_alias = "follow", short_alias = 'f')]
        wait: bool,
    },
    /// Lista as execuções do bot, das mais recentes para as mais antigas, com a origem (pedido, agenda ou PR).
    Runs {
        /// Nome do bot ou prefixo do id.
        bot: String,
        /// Quantas execuções mostrar (até 200).
        #[arg(short = 'n', long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=200))]
        limit: u32,
    },
}

#[derive(Subcommand)]
enum ScheduleAction {
    /// Lista os agendamentos: estado, recorrência, a próxima execução, o alvo e a última vez.
    Ls,
    /// Roda o agendamento agora ("Rodar agora" do app), sem mudar a próxima execução marcada.
    Run {
        /// Nome do agendamento ou prefixo do id.
        schedule: String,
        /// Acompanha a saída até a execução terminar.
        #[arg(short, long, visible_alias = "follow", short_alias = 'f')]
        wait: bool,
    },
    /// Liga o agendamento.
    On {
        /// Nome do agendamento ou prefixo do id.
        schedule: String,
    },
    /// Desliga o agendamento: ele para de rodar até ser ligado de novo.
    Off {
        /// Nome do agendamento ou prefixo do id.
        schedule: String,
    },
}

#[derive(Subcommand)]
enum McpAction {
    /// Mostra o que uma sessão do terminal recebe nesta pasta (ou em `--cwd`), e o que ficou de fora.
    Status {
        /// Pasta da sessão; padrão: a atual.
        #[arg(long)]
        cwd: Option<std::path::PathBuf>,
    },
    /// Liga as CLIs ao agent-vision: registra `av mcp` como o servidor `agent-vision` (Claude Code, Codex e
    /// Antigravity pelo `mcp add` delas; Oh My Pi no `mcp.json`, com backup) e instala a skill. Numa já ligada, só
    /// instala ou atualiza a skill. Sem agent: todas as que existirem.
    Install {
        /// claude_code, codex, omp ou agy.
        agents: Vec<String>,
    },
    /// Tira o servidor `agent-vision` das CLIs. Sem agent: de todas.
    Uninstall {
        /// claude_code, codex, omp ou agy.
        agents: Vec<String>,
    },
    /// Ponte stdio para o MCP de uma tarefa: o Antigravity, que não aceita servidor MCP no argv, a abre pelo
    /// `mcp_config.json` que o daemon grava. Repassa cada mensagem a `AV_MCP_URL` (só endereço local) com o token
    /// de `AV_MCP_TOKEN`, os dois herdados do ambiente da tarefa.
    Task,
    /// Mostra se cada CLI está ligada ao agent-vision e se a skill dele está instalada.
    Clis,
    /// Imprime uma skill do agent-vision, para instalar em outra CLI (`av mcp skill > .../agent-vision/SKILL.md`).
    Skill {
        /// `agent-vision` (usar o MCP e a `av`) ou `agent-vision-plugin` (escrever um plugin).
        #[arg(default_value = av_core::cli_skill::MAIN.name, value_parser = av_core::cli_skill::ALL.map(|skill| skill.name))]
        name: String,
    },
}

#[derive(Subcommand)]
enum ConnectionsAction {
    /// Lista os servidores MCP configurados nas CLIs que podem virar conexões; com nomes (ou `--all`),
    /// importa. Segredo escrito na configuração não é copiado: a conexão vem sem credencial, com aviso.
    Import {
        /// Nomes (como na CLI de origem) a importar.
        names: Vec<String>,
        /// Importa todos os que ainda não existem.
        #[arg(long)]
        all: bool,
    },
    /// Fala com uma conexão salva e lista as ferramentas dela.
    Test {
        name: String,
    },
}

#[derive(Subcommand)]
enum SkillsAction {
    /// Lista as skills das pastas das CLIs; com nomes (ou `--all`), copia para a biblioteca.
    Import {
        names: Vec<String>,
        /// Importa todas as que ainda não existem e atualiza as que mudaram na CLI (sem edição na biblioteca).
        #[arg(long)]
        all: bool,
    },
}

#[derive(Subcommand)]
enum DaemonAction {
    /// Para o daemon e espera ele sair. Antes, ele para os serviços, os plugins e as CLIs das tarefas em
    /// andamento, como no `SIGTERM`. O que roda dentro do app recusa: ele termina quando o app fecha.
    Stop,
    /// Mostra se o daemon está no ar, a versão dele (e se bate com a da CLI), há quanto tempo roda e o que
    /// está em andamento. Sai com código 1 se o daemon estiver parado.
    Status,
    /// Para o daemon, se estiver no ar, e sobe outro em segundo plano, com log em `logs/daemon.log`. Use
    /// depois de atualizar o `av`, para o daemon ficar na mesma versão da CLI.
    Restart,
    /// Faz o daemon subir sozinho com o computador: no Linux, pelo systemd do usuário; no Windows, por uma tarefa agendada ao entrar.
    Autostart {
        #[command(subcommand)]
        action: autostart::Action,
    },
    /// Mostra o fim do log do agent-vision, com as falhas do daemon e do app. Lê o arquivo direto, então serve com o daemon
    /// parado. O andamento de uma tarefa está em `av logs`.
    Logs {
        /// De quem é o log: `app` (o app desktop), `daemon` (o de `av daemon`, da CLI ou do app) ou `cef` (o Chromium do app).
        /// Sem a opção, o do app e o do daemon juntos, pela hora.
        #[arg(long, value_parser = av_daemon::logging::FILES)]
        file: Option<String>,
        /// Deste nível para cima: `error`, `warn`, `info`, `debug` ou `trace`.
        #[arg(long, default_value = "info")]
        level: av_daemon::logging::read::Level,
        /// Só os registros com este texto, sem diferenciar maiúsculas.
        #[arg(long)]
        search: Option<String>,
        /// Quantos registros mostrar.
        #[arg(long, short = 'n', default_value_t = 50)]
        lines: usize,
        /// Continua mostrando os que chegarem, até o `Ctrl+C`.
        #[arg(long, short)]
        follow: bool,
    },
}

#[derive(Subcommand)]
enum TokenAction {
    /// Imprime o token (cria o arquivo se ainda não existe), para scripts que chamam a API.
    Show,
    /// Troca o token por um novo. O daemon só lê o arquivo ao subir: pare o daemon (e o app) antes;
    /// com o daemon no ar, o comando recusa.
    Rotate,
    /// Cria um token com escopo para um sistema externo. O valor aparece uma única vez: o daemon guarda
    /// só o hash. Escopos: tasks:read, tasks:write, tasks:delete, worktrees:write, projects:read,
    /// projects:write, projects:clone, files:read, files:write, files:search, files:replace, presets:read, presets:write, events:read, work_items:read, work_items:write, workflows:read, workflows:run,
    /// changes:read, pulls:read, services:read, services:control, stats:read.
    Create {
        /// Nome do token (de 1 a 64 caracteres), para reconhecer quem usa.
        name: String,
        /// Escopo do token; repita para dar mais de um (`--scope tasks:read --scope events:read`).
        #[arg(long = "scope", value_name = "ESCOPO", required = true)]
        scopes: Vec<String>,
    },
    /// Lista os tokens com escopo (sem o valor): id, nome, escopos, criação e último uso.
    List,
    /// Revoga um token com escopo pelo id (ou o começo dele); ele para de valer na hora.
    Revoke {
        /// Id do token, ou um prefixo único.
        id: String,
    },
}

#[derive(Subcommand)]
enum FavoritesAction {
    /// Acrescenta um prompt aos favoritos.
    Add {
        /// Texto do prompt.
        #[arg(required = true)]
        text: Vec<String>,
    },
    /// Tira o favorito pelo número da listagem (`av favorites`).
    Rm {
        /// Número na listagem, a partir de 1.
        number: usize,
    },
}

#[derive(Subcommand)]
enum PreferencesAction {
    /// Acrescenta uma preferência, em até 300 caracteres.
    Add {
        /// O texto, como `PR sempre com imagens`.
        #[arg(required = true)]
        text: Vec<String>,
    },
    /// Apaga a preferência pelo número da listagem (`av preferences`).
    Rm {
        /// Número na listagem, a partir de 1.
        number: usize,
    },
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Imprime presets, projetos, bots e outras configurações em JSON (`av config export > av.json`).
    Export {
        /// Grava num arquivo em vez de imprimir.
        #[arg(short, long)]
        output: Option<std::path::PathBuf>,
    },
    /// Importa um arquivo gerado por `av config export` (`-` lê da entrada padrão).
    /// Presets, bots e agendamentos com o mesmo nome são atualizados.
    Import {
        /// Arquivo JSON, ou `-` para a entrada padrão.
        file: std::path::PathBuf,
    },
}

impl Cli {
    /// `av label` aceita `-refactor` como valor (`allow_hyphen_values`), e aí o clap também
    /// engole as flags que vierem depois das etiquetas. Devolve `--json`, `--clear`, `--addr` e `--help` ao lugar, e recusa
    /// as que não existem: `--clera` viraria a retirada de uma etiqueta que ninguém tem.
    fn normalized(mut self) -> Result<Self, clap::Error> {
        if let Command::Label { labels, clear, .. } = &mut self.command {
            let mut given = std::mem::take(labels).into_iter();
            while let Some(arg) = given.next() {
                match arg.as_str() {
                    "--json" => self.json = true,
                    "--clear" => *clear = true,
                    "--addr" => {
                        self.addr = given.next().ok_or_else(|| {
                            <Cli as clap::CommandFactory>::command().error(clap::error::ErrorKind::InvalidValue, "falta o endereço depois de `--addr`")
                        })?;
                    }
                    "--help" => return Err(Cli::try_parse_from(["av", "label", "--help"]).err().expect("a ajuda sai como erro do clap")),
                    other => match other.strip_prefix("--addr=") {
                        Some(addr) => self.addr = addr.to_owned(),
                        None if other.starts_with("--") => {
                            let message = format!("opção desconhecida: `{other}` (para tirar uma etiqueta, use um só `-`)");
                            return Err(<Cli as clap::CommandFactory>::command().error(clap::error::ErrorKind::UnknownArgument, message));
                        }
                        None => labels.push(arg),
                    },
                }
            }
        }
        Ok(self)
    }
}

fn main() -> ExitCode {
    // Antes do runtime, e por isso fora do `#[tokio::main]`: as threads dele já nascem com o alocador limitado
    // (`av_core::memory`).
    av_daemon::limit_allocator();
    start()
}

#[tokio::main]
async fn start() -> ExitCode {
    let cli = Cli::parse().normalized().unwrap_or_else(|e| e.exit());
    // O daemon e as pontes MCP ficam no ar: neles, a saída que fecha não é o leitor satisfeito do `| head`.
    let serves = matches!(cli.command, Command::Daemon { action: None, .. } | Command::Mcp { action: None | Some(McpAction::Task) } | Command::AgyHub(_));
    if !serves {
        quiet_closed_stdout();
    }
    match run(cli).await {
        Ok(code) => code,
        Err(e) if !serves && e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::BrokenPipe) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("erro: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// O panic do `println!` numa saída que o leitor fechou. Outra falha de escrita (disco cheio) não conta: o arquivo sairia cortado.
fn closed_stdout(message: &str) -> bool {
    // `EPIPE`; no Windows, `ERROR_BROKEN_PIPE` e `ERROR_NO_DATA`.
    let codes: &[&str] = if cfg!(windows) { &["(os error 109)", "(os error 232)"] } else { &["(os error 32)"] };
    message.starts_with("failed printing to stdout") && codes.iter().any(|code| message.contains(code))
}

/// `av logs | head`: quem lia já tem o que queria, e o `println!` seguinte daria panic. Sai em silêncio.
fn quiet_closed_stdout() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if info.payload().downcast_ref::<String>().is_some_and(|m| closed_stdout(m)) {
            std::process::exit(0);
        }
        default(info);
    }));
}

async fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    if let Command::SessionHook { agent, event, db } = &cli.command {
        session_hook::forward(&cli.addr, *agent, *event, db).await;
        return Ok(ExitCode::SUCCESS);
    }
    let client = Client::new(&cli.addr);
    match cli.command {
        Command::SessionHook { .. } => unreachable!("hooks não sobem o daemon"),
        Command::Update { check, restart, channel } => update::run(&client, &cli.addr, check, restart, channel, cli.json).await?,
        Command::Daemon { action: Some(DaemonAction::Stop), .. } => {
            if client.stop_daemon().await? {
                eprintln!("daemon em {} parado", cli.addr);
            } else {
                eprintln!("o daemon em {} não estava no ar", cli.addr);
            }
        }
        Command::Daemon { action: Some(DaemonAction::Status), .. } => {
            let health = client.health_info().await;
            if cli.json {
                print_json(&serde_json::json!({
                    "running": health.is_some(),
                    "addr": cli.addr,
                    "cli_version": env!("CARGO_PKG_VERSION"),
                    "health": health,
                }))?;
            } else {
                print!("{}", render::daemon_status(&cli.addr, health.as_ref(), env!("CARGO_PKG_VERSION")));
            }
            if health.is_none() {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Daemon { action: Some(DaemonAction::Restart), .. } => {
            if client.stop_daemon().await? {
                eprintln!("daemon em {} parado", cli.addr);
            }
            client.ensure_daemon().await?;
        }
        Command::Daemon { action: Some(DaemonAction::Autostart { action }), .. } => return autostart::run(&client, &cli.addr, action, cli.json).await,
        Command::Daemon { action: Some(DaemonAction::Logs { file, level, search, lines, follow }), .. } => {
            daemon_logs(file, Filter { level, text: search.unwrap_or_default(), limit: lines }, follow, cli.json).await?;
        }
        Command::Daemon { exit_on_eof, action: None } => {
            av_daemon::logging::init(av_daemon::logging::DAEMON);
            let config = av_daemon::Config::from_env().and_then(|mut config| {
                config.addr = cli.addr.parse().context("endereço inválido")?;
                Ok(config)
            });
            let mut config = config.inspect_err(|e| tracing::error!("o daemon não subiu: {e:#}"))?;
            // Com `--exit-on-eof` o daemon tem dono (quem segura a entrada padrão), que é quem o desliga.
            config.api_shutdown = !exit_on_eof;
            let shutdown = async move {
                tokio::select! {
                    _ = av_daemon::launch::stop_signal() => {}
                    _ = stdin_closed(), if exit_on_eof => {}
                }
            };
            av_daemon::serve(config, shutdown).await.inspect_err(|e| tracing::error!("o daemon parou com erro: {e:#}"))?;
        }
        Command::Agents => {
            let agents = client.agents().await?;
            if cli.json {
                print_json(&agents)?;
            } else {
                agents.iter().for_each(render::agent);
            }
        }
        Command::Run {
            agent,
            prompt,
            cwd,
            role,
            model,
            account,
            effort,
            autonomy,
            worktree,
            mode,
            follow,
            after,
            at,
            daily,
            timeout,
            also,
        } => {
            // Valida o horário antes de subir o daemon ou resolver ids.
            let start_at = at.as_deref().map(|at| args::parse_at(at, &chrono::Local::now())).transpose()?;
            if let Some(mode) = mode {
                mode::check_flags(mode, role.is_some(), worktree, !also.is_empty())?;
            }
            client.ensure_daemon().await?;
            let after = match after {
                Some(id) => Some(client.resolve(&id).await?),
                None => None,
            };
            let cwd = std::path::absolute(&cwd)?.display().to_string();
            // Um agent pelo nome, ou um preset; as opções da linha de comando ganham do preset.
            let presets = match agent.parse::<AgentKind>() {
                Ok(_) if mode.is_none() => Vec::new(),
                _ => client.presets().await?,
            };
            let plan = mode.map(|mode| mode::plan(mode, &agent, worktree, &presets)).transpose()?;
            let preset = match (&plan, agent.parse::<AgentKind>()) {
                (Some(plan), _) => plan.preset,
                (None, Ok(_)) => None,
                (None, Err(_)) => Some(
                    presets
                        .iter()
                        .find(|p| p.name.to_lowercase() == agent.to_lowercase())
                        .with_context(|| format!("`{agent}` não é um agent (claude, codex, omp, agy) nem um preset"))?,
                ),
            };
            let spec = TaskSpec {
                base_branch: None,
                shared_dirs: Vec::new(),
                panels: false,
                agent: match (&plan, preset) {
                    (Some(plan), _) => plan.agent,
                    (None, Some(p)) => p.agent,
                    (None, None) => agent.parse().map_err(anyhow::Error::msg)?,
                },
                prompt: prompt.join(" "),
                cwd,
                role,
                model: model.or_else(|| match &plan {
                    Some(plan) => plan.model.clone(),
                    None => preset.and_then(|p| p.model.clone()),
                }),
                effort: effort.or_else(|| match &plan {
                    Some(plan) => plan.effort.clone(),
                    None => preset.and_then(|p| p.effort.clone()),
                }),
                autonomy: autonomy.or(plan.as_ref().map(|p| p.autonomy)).or(preset.map(|p| p.autonomy)).unwrap_or_default(),
                // Com --also, todas em worktree: é o que permite comparar as respostas.
                isolated: worktree || !also.is_empty() || plan.as_ref().map_or(preset.is_some_and(|p| p.isolated), |p| p.isolated),
                source: None,
                related: Vec::new(),
                preset_id: preset.map(|p| p.id),
                instructions: None,
                delegates_to: None,
                after,
                start_at,
                repeat_daily: daily,
                auto_retry: 0,
                review_with: plan.as_ref().and_then(|p| p.review_with).map(|p| p.id),
                review_of: None,
                criteria: Vec::new(),
                timeout_secs: timeout,
                chat: false,
                chat_kind: Default::default(),
                mcp_servers: Vec::new(),
                plugin_tools: Vec::new(),
                connections: None,
                skills: None,
                account,
                chosen_by: None,
            };
            // Só um aviso, no stderr: se a lista não vier, a tarefa vai do mesmo jeito.
            if let Ok(tasks) = client.tasks(1000, &TaskQuery { active: true, ..Default::default() }).await
                && let Some(busy) = mode::busy_folder(&spec, &tasks, chrono::Utc::now())
            {
                let id = busy.id.simple().to_string();
                eprintln!(
                    "aviso: a tarefa {} já escreve nesta pasta, e as duas podem se atropelar (use --worktree ou --mode review para isolar)",
                    &id[..8]
                );
            }
            let task = client.submit(&spec).await?;
            if also.is_empty() {
                if cli.json && follow {
                    return follow_jsonl(&client, task.id, None).await;
                }
                if cli.json {
                    print_json(&task)?;
                    return Ok(ExitCode::SUCCESS);
                }
                render::created(&task);
                if let Some(text) = render::waiting(&task) {
                    println!("{text}");
                }
                if follow {
                    return follow_task(&client, task.id, None).await;
                }
                return Ok(ExitCode::SUCCESS);
            }
            let mut tasks = vec![task];
            let mut failed = false;
            for spec in args::also_specs(&spec, &also) {
                match client.submit(&spec).await {
                    Ok(task) => tasks.push(task),
                    // As que já foram continuam; só avisa a que não deu.
                    Err(e) => {
                        failed = true;
                        eprintln!("erro ao delegar a {}: {e:#}", spec.agent.label());
                    }
                }
            }
            if cli.json {
                print_json(&tasks)?;
            } else {
                for task in &tasks {
                    render::created(task);
                }
                if let Some(text) = render::waiting(&tasks[0]) {
                    println!("{text}");
                }
                print!("{}", render::compare_hint(&tasks));
            }
            if failed {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Export { id, output, no_tools, thinking } => {
            let id = client.resolve(&id).await?;
            let markdown = client.export(id, !no_tools, thinking).await?;
            match output {
                Some(path) => {
                    std::fs::write(&path, markdown).with_context(|| format!("não deu para gravar {}", path.display()))?;
                    eprintln!("conversa gravada em {}", path.display());
                }
                None => print!("{markdown}"),
            }
        }
        Command::Prune { days, include_review, dry_run } => {
            let report = client.prune(days, include_review, dry_run).await?;
            if cli.json {
                print_json(&report)?;
            } else {
                println!("{}", render::prune_text(&report, days));
            }
        }
        Command::Search { query, limit } => {
            let results = client.search(&query.join(" "), limit).await?;
            if cli.json {
                print_json(&results)?;
            } else {
                print!("{}", render::search_text(&results, color()));
            }
        }
        Command::Watch { all, limit } => watch::run(&client, all, limit, cli.json).await?,
        Command::Usage { days, csv: true, sep, source, .. } => {
            let tz_offset = chrono::Local::now().offset().local_minus_utc() / 60;
            print!("{}", client.usage_csv(days, tz_offset, &source, sep).await?);
        }
        Command::Usage { days, by, source, .. } => {
            let tz_offset = chrono::Local::now().offset().local_minus_utc() / 60;
            let rows = client.usage(days, tz_offset, &source).await?;
            let projects = match by {
                render::UsageBy::Project => client.projects().await?,
                _ => Vec::new(),
            };
            let groups = render::usage_groups(&rows, by, &projects);
            if cli.json {
                let total = render::usage_total(&groups);
                print_json(&serde_json::json!({ "days": days, "by": by, "total": total, "groups": groups }))?;
            } else {
                print!("{}", render::usage_text(&groups, days, by, color()));
            }
        }
        Command::Bot { action: BotAction::Ls } => {
            let bots = client.bot_summaries().await?;
            if cli.json {
                print_json(&bots)?;
            } else {
                print!("{}", render::bots_text(&bots, chrono::Utc::now(), color()));
            }
        }
        Command::Bot { action: BotAction::Run { bot, prompt, project, wait } } => {
            client.ensure_daemon().await?;
            let bots = client.bot_summaries().await?;
            let bot = &args::find_named(&bots, &bot, |s| (s.bot.name.as_str(), s.bot.id), "bot", "av bot ls")?.bot;
            let project = match project {
                Some(query) => {
                    let projects = client.projects().await?;
                    let cwd = std::env::current_dir()?.display().to_string();
                    Some(args::find_project(&projects, &query, &cwd)?.id)
                }
                None => None,
            };
            let task = client.bot_run(bot.id, &prompt.join(" "), project).await?;
            if cli.json {
                if wait {
                    return follow_jsonl(&client, task.id, None).await;
                }
                print_json(&task)?;
            } else {
                println!("{}", render::run_opened(&task, color()));
                if wait {
                    return follow_task(&client, task.id, None).await;
                }
            }
        }
        Command::Bot { action: BotAction::Runs { bot, limit } } => {
            let bots = client.bot_summaries().await?;
            let bot = &args::find_named(&bots, &bot, |s| (s.bot.name.as_str(), s.bot.id), "bot", "av bot ls")?.bot;
            let runs = client.bot_runs(bot.id, limit as usize).await?;
            if cli.json {
                print_json(&runs)?;
            } else {
                print!("{}", render::bot_runs_text(&runs, chrono::Utc::now(), color()));
            }
        }
        Command::Schedule { action: ScheduleAction::Ls } => {
            let schedules = client.schedules().await?;
            if cli.json {
                print_json(&schedules)?;
            } else {
                let bots: Vec<_> = client.bot_summaries().await?.into_iter().map(|s| s.bot).collect();
                let projects = client.projects().await?;
                print!("{}", render::schedules_text(&schedules, &bots, &projects, chrono::Utc::now(), color()));
            }
        }
        Command::Schedule { action: ScheduleAction::Run { schedule, wait } } => {
            client.ensure_daemon().await?;
            let schedules = client.schedules().await?;
            let schedule = args::find_named(&schedules, &schedule, |s| (s.name.as_str(), s.id), "agendamento", "av schedule ls")?;
            if matches!(schedule.target, av_core::schedules::ScheduleTarget::Workflow { .. }) {
                let run = client.run_schedule_workflow(schedule.id).await?;
                return follow_workflow(&client, run, wait, cli.json).await;
            }
            let task = client.run_schedule(schedule.id).await?;
            if cli.json {
                if wait {
                    return follow_jsonl(&client, task.id, None).await;
                }
                print_json(&task)?;
            } else {
                println!("{}", render::run_opened(&task, color()));
                if wait {
                    return follow_task(&client, task.id, None).await;
                }
            }
        }
        command @ Command::Schedule { action: ScheduleAction::On { .. } | ScheduleAction::Off { .. } } => {
            let (enabled, query) = match command {
                Command::Schedule { action: ScheduleAction::On { schedule } } => (true, schedule),
                Command::Schedule { action: ScheduleAction::Off { schedule } } => (false, schedule),
                _ => unreachable!(),
            };
            let schedules = client.schedules().await?;
            let schedule = args::find_named(&schedules, &query, |s| (s.name.as_str(), s.id), "agendamento", "av schedule ls")?;
            let updated = client.set_schedule_enabled(schedule, enabled).await?;
            if cli.json {
                print_json(&updated)?;
            } else {
                println!("{}", render::schedule_toggled(&updated, chrono::Utc::now()));
            }
        }
        Command::Machine { action } => machine::run(&client, action, cli.json).await?,
        Command::Remote { command } => return remote::run(&client, command, cli.json).await,
        Command::Workflow { action } => return workflow::run(&client, action, cli.json).await,
        Command::Projects => {
            let projects = client.projects().await?;
            if cli.json {
                print_json(&projects)?;
            } else if projects.is_empty() {
                println!("nenhum projeto cadastrado");
            } else {
                for project in &projects {
                    println!("{}", render::project_line(project, color()));
                }
            }
        }
        Command::Clone { url, name, branch, recent, into } => {
            let into = into.map(std::path::absolute).transpose()?;
            let body = serde_json::json!({ "url": url, "name": name, "branch": branch, "recent": recent, "into": into });
            let job = follow_job(&client, client.clone_project(&body).await?).await?;
            let id = job.result.as_ref().and_then(|r| r["project_id"].as_str()).unwrap_or_default().to_owned();
            let projects = client.projects().await?;
            let project = projects.iter().find(|p| p.id.to_string() == id).context("o projeto clonado sumiu da lista")?;
            if cli.json {
                print_json(project)?;
            } else {
                println!("{}", render::project_line(project, color()));
            }
        }
        Command::Fetch { project } => {
            let projects = client.projects().await?;
            let cwd = std::env::current_dir()?.display().to_string();
            let target = args::find_project(&projects, &project, &cwd)?;
            let job = follow_job(&client, client.fetch_project(target.id).await?).await?;
            let report: av_core::git::PullReport = serde_json::from_value(job.result.unwrap_or_default())?;
            if cli.json {
                print_json(&report)?;
            } else {
                println!("{}: {}", target.name, render::pull_text(&report));
            }
        }
        Command::Doctor => {
            let report = client.problems(true).await?;
            if cli.json {
                print_json(&report)?;
            } else {
                render::doctor(&report);
            }
            if report.problems.iter().any(|problem| problem.severity == av_core::problems::Severity::Error) {
                std::process::exit(1);
            }
        }
        Command::Diagnostics { command: DiagnosticsCommand::Export { output } } => {
            let report = serde_json::to_string_pretty(&client.diagnostics().await?)?;
            match output {
                None => {
                    println!("{report}");
                    // Fora do JSON, para `av diagnostics export > arquivo` também servir.
                    eprintln!("Confira o que vai sair e grave com --output <ARQUIVO>.");
                }
                Some(path) => {
                    // Sem trocar um arquivo que já existe.
                    let mut file = std::fs::File::create_new(&path).with_context(|| format!("não deu para criar {}", path.display()))?;
                    std::io::Write::write_all(&mut file, format!("{report}\n").as_bytes())?;
                    println!("diagnóstico gravado em {}", path.display());
                }
            }
        }
        Command::Deliveries { project, days } => {
            let projects = client.projects().await?;
            let cwd = std::env::current_dir()?.display().to_string();
            let target = args::find_project(&projects, &project, &cwd)?;
            let tz_offset = chrono::Local::now().offset().local_minus_utc() / 60;
            let groups = client.project_deliveries(target.id, days, tz_offset).await?;
            if cli.json {
                print_json(&groups)?;
            } else {
                print!("{}", render::deliveries(target, &groups, days, color()));
            }
        }
        command @ (Command::Pause { .. } | Command::Resume { .. }) => {
            let (paused, project) = match command {
                Command::Pause { project } => (true, project),
                Command::Resume { project } => (false, project),
                _ => unreachable!(),
            };
            let projects = client.projects().await?;
            let cwd = std::env::current_dir()?.display().to_string();
            let target = args::find_project(&projects, &project, &cwd)?;
            let updated: av_core::Project = client.set_project_paused(target.id, paused).await?;
            if cli.json {
                print_json(&updated)?;
            } else {
                println!("{} {}", updated.name, if paused { "pausado: tarefas novas esperam na fila" } else { "retomado" });
            }
        }
        Command::Presets => {
            let presets = client.presets().await?;
            if cli.json {
                print_json(&presets)?;
            } else {
                presets.iter().for_each(render::preset);
            }
        }
        Command::Ps { all, limit, label, project, agent, status, csv, sep } => {
            let project = match project {
                Some(query) => {
                    let projects = client.projects().await?;
                    let cwd = std::env::current_dir()?.display().to_string();
                    Some(args::find_project(&projects, &query, &cwd)?.id)
                }
                None => None,
            };
            // Um status pedido vale por si: o filtro de ativas esconderia as encerradas.
            let all = all || status.is_some();
            // O filtro do cliente repete o do daemon: um daemon antigo ignora `active`.
            let tasks: Vec<_> = client
                .tasks(limit, &TaskQuery { active: !all, label, project, agent, status })
                .await?
                .into_iter()
                .filter(|t| all || !t.status.is_settled())
                .take(limit)
                .collect();
            if csv {
                print!("{}", av_core::export::tasks_csv(&tasks, if sep == ";" { ';' } else { ',' }));
            } else if cli.json {
                print_json(&tasks)?;
            } else {
                render::task_table(&tasks, all);
                if let Some(note) = render::list_cut(tasks.len(), limit) {
                    eprintln!("{note}");
                }
            }
        }
        Command::Models { agent, refresh, account } => {
            let models = client.models(agent, account.as_deref(), false, refresh).await?;
            if cli.json {
                print_json(&models)?;
            } else {
                models.iter().for_each(render::model);
            }
        }
        Command::Show { id } => {
            let id = client.resolve(&id).await?;
            let task = client.task(id).await?;
            if cli.json {
                print_json(&task)?;
                return Ok(ExitCode::SUCCESS);
            }
            // Só o catálogo em cache: abrir a CLI para achar um nome deixaria o `show` lento.
            let name = match &task.spec.model {
                Some(model) => client
                    .models(task.spec.agent, task.spec.account.as_deref(), true, false)
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .find(|m| &m.id == model)
                    .map(|m| m.name),
                None => None,
            };
            // Esperando você: os pedidos de permissão abertos, para saber o que responder no app.
            let asks = if task.waiting == Some(av_core::WaitReason::Permission) {
                render::open_permissions(&client.tail_events(id, 200).await.unwrap_or_default())
            } else {
                Vec::new()
            };
            render::task_detail(&task, name.as_deref(), &asks);
        }
        Command::Wait { ids, timeout } => {
            let mut resolved = Vec::new();
            for id in &ids {
                resolved.push(client.resolve(id).await?);
            }
            let deadline = timeout.map(|t| std::time::Instant::now() + std::time::Duration::from_secs(t.into()));
            let tasks = loop {
                let left = deadline.map(|d| d.saturating_duration_since(std::time::Instant::now()).as_secs());
                let tasks = client.wait(&resolved, left.unwrap_or(60).clamp(1, 60)).await?;
                if tasks.iter().all(|t| t.status.is_settled()) || left.is_some_and(|l| l <= 1) {
                    break tasks;
                }
            };
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&tasks)?);
            } else {
                for task in &tasks {
                    match task.failure.filter(|_| task.status == av_core::TaskStatus::Failed) {
                        Some(kind) => println!("{} {} ({})", render::short(task.id), task.status.as_str(), av_core::problems::failure_text(kind)),
                        None => println!("{} {}", render::short(task.id), task.status.as_str()),
                    }
                }
            }
            let code = args::wait_code(&tasks);
            if code != 0 {
                std::process::exit(code);
            }
        }
        Command::Logs { id, follow, since, only, tail } => {
            let id = client.resolve(&id).await?;
            if follow && cli.json {
                return follow_jsonl(&client, id, tail).await;
            }
            if follow {
                return follow_task(&client, id, tail).await;
            }
            let cutoff = since.map(|secs| chrono::Utc::now() - chrono::Duration::seconds(secs.into()));
            let events = match tail {
                Some(n) if cutoff.is_none() && only.is_empty() => client.tail_events(id, n).await?,
                // O daemon corta a cauda antes de qualquer filtro: com filtro, lê tudo e corta aqui.
                _ => {
                    let events = client.events(id, None).await?.into_iter().filter(|ev| args::keep_event(ev, cutoff, &only));
                    args::last(events.collect(), tail.unwrap_or(usize::MAX))
                }
            };
            if cli.json {
                print_json(&events)?;
            } else {
                for ev in &events {
                    render::event(ev);
                }
            }
        }
        Command::Tree { id } => {
            let id = client.resolve(&id).await?;
            let tasks = client.tree(id).await?;
            if cli.json {
                print_json(&tasks)?;
            } else {
                print!("{}", render::tree_text(&tasks, id, color()));
            }
        }
        Command::Diff { id, stat, patch } => {
            let id = client.resolve(&id).await?;
            if patch {
                std::io::Write::write_all(&mut std::io::stdout().lock(), &client.patch(id).await?)?;
            } else {
            let review = client.review(id).await?;
            if cli.json {
                print_json(&review)?;
            } else if stat {
                print!("{}", render::diff_stat(&review, color()));
            } else {
                print!("{}", render::diff_text(&review, color()));
            }
            }
        }
        Command::Merge { id } => {
            let id = client.resolve(&id).await?;
            let task = client
                .merge_worktree(id)
                .await
                .with_context(|| format!("não deu para mesclar a worktree de {}", render::short(id)))?;
            if cli.json {
                print_json(&task)?;
            } else {
                render::out(&render::merged(&task));
            }
        }
        Command::Discard { id } => {
            let id = client.resolve(&id).await?;
            let task = client
                .discard_worktree(id)
                .await
                .with_context(|| format!("não deu para descartar a worktree de {}", render::short(id)))?;
            if cli.json {
                print_json(&task)?;
            } else {
                render::out(&render::discarded(&task));
            }
        }
        Command::Kill { id } => {
            let id = client.resolve(&id).await?;
            client.cancel(id).await?;
            if cli.json {
                // O daemon só aceita o pedido: a tarefa para um instante depois.
                print_json(&serde_json::json!({ "id": id, "cancel_requested": true }))?;
            } else {
                println!("cancelamento solicitado para {}", render::short(id));
            }
        }
        Command::Start { id } => {
            let id = client.resolve(&id).await?;
            client.start_now(id).await?;
            if cli.json {
                print_json(&serde_json::json!({ "id": id, "start_requested": true }))?;
            } else {
                println!("tarefa {} começando agora", render::short(id));
            }
        }
        Command::Rm { id } => {
            let id = client.resolve(&id).await?;
            client.delete(id).await?;
            if cli.json {
                print_json(&serde_json::json!({ "id": id, "deleted": true }))?;
            } else {
                println!("tarefa {} apagada", render::short(id));
            }
        }
        Command::Send {
            id,
            message,
            follow,
        } => {
            let id = client.resolve(&id).await?;
            let task = client.send_message(id, &message.join(" ")).await?;
            if cli.json {
                if follow {
                    return follow_jsonl(&client, id, None).await;
                }
                print_json(&task)?;
                return Ok(ExitCode::SUCCESS);
            }
            println!("mensagem enviada ({}º turno)", task.turns);
            if follow {
                return follow_task(&client, id, None).await;
            }
        }
        Command::Answer { id, answer, question } => {
            let task = client.task(client.resolve(&id).await?).await?;
            let open: Vec<_> = task.questions.iter().filter(|q| q.is_open()).collect();
            let said = answer.join(" ");
            if said.trim().is_empty() {
                if cli.json {
                    print_json(&open)?;
                } else {
                    render::questions(&open);
                }
                return Ok(ExitCode::SUCCESS);
            }
            let asked = match (question, open.as_slice()) {
                (Some(number), open) => open.iter().find(|q| q.number == number).with_context(|| format!("a pergunta #{number} não está aberta"))?,
                (None, [one]) => one,
                (None, []) => bail!("a tarefa não tem pergunta aberta; se ela terminou com uma, responda com `av send`"),
                (None, _) => bail!("há mais de uma pergunta aberta: diga qual com --question (veja `av answer {id}`)"),
            };
            let task = client.answer_question(task.id, asked.number, &asked.answer_from(&said)).await?;
            if cli.json {
                print_json(&task)?;
            } else {
                println!("resposta enviada à pergunta #{}", asked.number);
            }
        }
        Command::Retry { id, follow } => {
            let id = client.resolve(&id).await?;
            let task = client.retry(id).await?;
            if cli.json {
                if follow {
                    return follow_jsonl(&client, task.id, None).await;
                }
                print_json(&task)?;
                return Ok(ExitCode::SUCCESS);
            }
            render::created(&task);
            if follow {
                return follow_task(&client, task.id, None).await;
            }
        }
        Command::Pin { id } => pin(&client, &id, true, cli.json).await?,
        Command::Unpin { id } => pin(&client, &id, false, cli.json).await?,
        Command::Note { id, text, clear } => {
            let id = client.resolve(&id).await?;
            let task = if clear || !text.is_empty() {
                client.annotate(id, None, Some(&text.join(" ")), None).await?
            } else {
                client.task(id).await?
            };
            if cli.json {
                print_json(&serde_json::json!({ "id": task.id, "notes": task.notes }))?;
            } else if task.notes.is_empty() {
                println!("{} sem anotação", render::short(task.id));
            } else {
                println!("{}", task.notes);
            }
        }
        Command::Label { id, labels, clear } => {
            if clear && !labels.is_empty() {
                bail!("use --clear sozinho ou passe as etiquetas, não os dois");
            }
            let id = client.resolve(&id).await?;
            let task = if clear {
                client.annotate(id, None, None, Some(&[])).await?
            } else {
                let task = client.task(id).await?;
                if labels.is_empty() {
                    task
                } else {
                    let next = args::apply_labels(&task.labels, &labels)?;
                    client.annotate(id, None, None, Some(&next)).await?
                }
            };
            if cli.json {
                print_json(&serde_json::json!({ "id": task.id, "labels": task.labels }))?;
            } else {
                println!("{}", render::labels_text(&task));
            }
        }
        Command::Comment { id, text } => {
            let id = client.resolve(&id).await?;
            let body = if text.is_empty() {
                let task = client.task(id).await?;
                if task.spec.source.is_none() {
                    bail!("a tarefa {} não saiu de uma issue nem de um work item", render::short(id));
                }
                render::default_comment(&task)
            } else {
                text.join(" ")
            };
            let reply = client.comment_on_source(id, &body).await?;
            if cli.json {
                print_json(&reply)?;
            } else {
                println!("comentário enviado: {}", reply["url"].as_str().unwrap_or("-"));
            }
        }
        Command::SourceState { id, state } => {
            let id = client.resolve(&id).await?;
            let task = client.task(id).await?;
            let Some(source) = task.spec.source.clone() else {
                bail!("a tarefa {} não saiu de uma issue nem de um work item", render::short(id));
            };
            // As rotas são por projeto: o cadastrado que contém a pasta da tarefa (o mais específico).
            let cwd = std::path::Path::new(&task.spec.cwd);
            let project = client
                .projects()
                .await?
                .into_iter()
                .filter(|p| cwd.starts_with(&p.path))
                .max_by_key(|p| p.path.len())
                .ok_or_else(|| anyhow::anyhow!("a pasta da tarefa ({}) não está num projeto cadastrado", task.spec.cwd))?;
            let provider = source.provider.as_str();
            match state {
                Some(state) => {
                    let reply = client.set_work_item_state(project.id, provider, &source.id, &state).await?;
                    if cli.json {
                        print_json(&reply)?;
                    } else {
                        println!("estado de {} mudado para {state}", source.url);
                    }
                }
                None => {
                    let states = client.work_item_states(project.id, provider, &source.id).await?;
                    if cli.json {
                        print_json(&states)?;
                    } else {
                        for s in states {
                            let mark = if s.current { "*" } else { " " };
                            let label = if s.label == s.id { String::new() } else { format!("  ({})", s.label) };
                            println!("{mark} {}{label}", s.id);
                        }
                    }
                }
            }
        }
        Command::Config { action: ConfigAction::Export { output } } => {
            let bundle = serde_json::to_string_pretty(&client.config_export().await?)?;
            match output {
                Some(path) => {
                    std::fs::write(&path, format!("{bundle}\n"))
                        .with_context(|| format!("não deu para gravar {}", path.display()))?;
                    eprintln!("configuração gravada em {}", path.display());
                }
                None => println!("{bundle}"),
            }
        }
        Command::Token { action: TokenAction::Show } => {
            let db = av_daemon::token::client_db_path();
            println!("{}", av_daemon::token::load_or_create(&db)?);
        }
        Command::Token { action: TokenAction::Rotate } => {
            if client.health().await {
                bail!(
                    "o daemon em {} está no ar e só lê o token ao subir; pare o daemon (e o app) e rode de novo",
                    cli.addr
                );
            }
            let db = av_daemon::token::client_db_path();
            av_daemon::token::rotate(&db)?;
            let path = av_daemon::token::path_for(&db).expect("banco em arquivo");
            eprintln!("token trocado em {}; vale na próxima subida do daemon", path.display());
        }
        Command::Token { action: TokenAction::Create { name, scopes } } => {
            client.ensure_daemon().await?;
            let created = client.create_token(&name, &scopes).await?;
            if cli.json {
                print_json(&created)?;
            } else {
                println!("{}", created.token);
                eprintln!(
                    "token {} ({}) criado com {}; guarde o valor acima: ele não aparece de novo",
                    created.id,
                    created.name,
                    created.scopes.join(", ")
                );
            }
        }
        Command::Token { action: TokenAction::List } => {
            client.ensure_daemon().await?;
            let tokens = client.tokens().await?;
            if cli.json {
                print_json(&tokens)?;
            } else if tokens.is_empty() {
                println!("nenhum token com escopo");
            } else {
                for token in &tokens {
                    println!("{}", render::api_token_line(token, color()));
                }
            }
        }
        Command::Token { action: TokenAction::Revoke { id } } => {
            client.ensure_daemon().await?;
            let tokens = client.tokens().await?;
            let token = args::find_api_token(&tokens, &id)?;
            client.revoke_token(token.id).await?;
            eprintln!("token {} ({}) revogado", token.id, token.name);
        }
        // Ligar é o usuário aceitar que o código rode. Evita o descuido de um agent, mas não o isola: ele alcança o token mestre.
        Command::Plugin { action: plugin::PluginAction::Enable { ref id, .. } } if plugin::in_task() => {
            bail!("quem liga um plugin é o usuário: ele revisa e liga o {id} pelo cartão da conversa, ou em Configurações → Plugins")
        }
        Command::Plugin { action } => return plugin::run(&client, action, cli.json).await,
        Command::Mcp { action: None } => {
            // O protocolo é a saída padrão: nada de avisos nela.
            return mcp::serve(client).await.map(|()| ExitCode::SUCCESS);
        }
        Command::Mcp { action: Some(McpAction::Status { cwd }) } => {
            client.ensure_daemon().await?;
            let dir = match cwd {
                Some(dir) => av_core::paths::canonicalize(&dir).with_context(|| format!("pasta {}", dir.display()))?,
                None => std::env::current_dir()?,
            };
            let status = client.hub_status(&dir.display().to_string()).await?;
            if cli.json {
                print_json(&status)?;
            } else {
                print!("{}", render::hub_status_text(&status));
            }
        }
        Command::AgyHub(options) => return agy_hub::serve(options).await.map(|()| ExitCode::SUCCESS),
        Command::Mcp { action: Some(McpAction::Task) } => {
            return mcp::serve_task().await.map(|()| ExitCode::SUCCESS);
        }
        Command::Mcp { action: Some(McpAction::Skill { name }) } => {
            let skill = av_core::cli_skill::ALL.into_iter().find(|skill| skill.name == name).unwrap_or(av_core::cli_skill::MAIN);
            print!("{}", skill.text());
        }
        Command::Mcp { action: Some(McpAction::Clis) } => {
            client.ensure_daemon().await?;
            let links = client.cli_links().await?;
            if cli.json {
                print_json(&links)?;
            } else {
                let list: Vec<av_core::cli_link::CliLink> = serde_json::from_value(links["clis"].clone())?;
                print!("{}", render::cli_links_text(&list));
            }
        }
        Command::Mcp { action: Some(action @ (McpAction::Install { .. } | McpAction::Uninstall { .. })) } => {
            let (on, agents) = match action {
                McpAction::Install { agents } => (true, agents),
                McpAction::Uninstall { agents } => (false, agents),
                _ => unreachable!("filtrado no padrão"),
            };
            client.ensure_daemon().await?;
            let current: Vec<av_core::cli_link::CliLink> = serde_json::from_value(client.cli_links().await?["clis"].clone())?;
            let chosen: Vec<AgentKind> =
                agents.iter().map(|a| a.parse::<AgentKind>().map_err(|e| anyhow::anyhow!("{e}"))).collect::<anyhow::Result<_>>()?;
            let targets = args::link_targets(&current, &chosen, on);
            let (mut last, mut failed) = (None, false);
            for target in targets {
                let (agent, account) = (target.agent, target.account.as_deref());
                // Já ligada, com o programa no lugar: só a skill, sem mexer na configuração da CLI.
                let ready = on && target.linked && target.command_found;
                let done = if ready { client.install_cli_skill(agent, account).await } else { client.set_cli_link(agent, account, on).await };
                let name = render::cli_name(target);
                match done {
                    Ok(links) => {
                        eprintln!("{name}: {}", if on { "ligado" } else { "desligado" });
                        last = Some(links);
                    }
                    Err(e) => {
                        eprintln!("{name}: {e:#}");
                        failed = true;
                    }
                }
            }
            let links = match last {
                Some(links) => links,
                None => client.cli_links().await?,
            };
            let list: Vec<av_core::cli_link::CliLink> = serde_json::from_value(links["clis"].clone())?;
            print!("{}", render::cli_links_text(&list));
            if failed {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Connections { action: None } => {
            client.ensure_daemon().await?;
            let list = client.connections().await?;
            if cli.json {
                print_json(&list)?;
            } else if list.is_empty() {
                println!("nenhuma conexão (av connections import, ou Configurações → Conexões no app)");
            } else {
                for connection in &list {
                    println!("{}", render::connection_line(connection));
                }
            }
        }
        Command::Connections { action: Some(ConnectionsAction::Import { names, all }) } => {
            client.ensure_daemon().await?;
            let candidates = client.connection_candidates().await?;
            if names.is_empty() && !all {
                if cli.json {
                    print_json(&candidates)?;
                } else if candidates.is_empty() {
                    println!("nenhum servidor MCP achado nas configurações das CLIs");
                } else {
                    for c in &candidates {
                        let state = match (&c.duplicate_of, c.exists) {
                            (Some(name), _) => format!("  (já existe como {name})"),
                            (None, true) => "  (nome já usado)".to_owned(),
                            _ => String::new(),
                        };
                        println!("{}  [{}] → {}{state}", c.source_name, c.origin, c.connection.name);
                        for warning in &c.warnings {
                            println!("    aviso: {warning}");
                        }
                    }
                    eprintln!("importe com: av connections import <nome>... (ou --all)");
                }
                return Ok(ExitCode::SUCCESS);
            }
            let wanted = |c: &av_core::cli_config::ConnectionCandidate| names.iter().any(|n| n == &c.source_name || n == &c.connection.name);
            let missing = args::missing(&names, |n| candidates.iter().any(|c| n == c.source_name || n == c.connection.name));
            let mut failed = !missing.is_empty();
            for name in missing {
                eprintln!("{name}: nenhuma CLI tem um servidor MCP com esse nome (veja `av connections import`)");
            }
            for c in candidates.iter().filter(|c| all || wanted(c)) {
                if c.duplicate_of.is_some() || c.exists {
                    // Pedida pelo nome e já no lugar: nada a fazer, mas não em silêncio.
                    if wanted(c) {
                        eprintln!("{}: já existe como {}", c.source_name, c.duplicate_of.as_ref().unwrap_or(&c.connection.name));
                    }
                    continue;
                }
                match client.create_connection(&c.connection).await {
                    Ok(created) => eprintln!("importada: {}", render::connection_line(&created)),
                    Err(e) => {
                        eprintln!("{}: {e:#}", c.source_name);
                        failed = true;
                    }
                }
            }
            if failed {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Connections { action: Some(ConnectionsAction::Test { name }) } => {
            client.ensure_daemon().await?;
            let list = client.connections().await?;
            let connection = list.iter().find(|c| c.name == name).ok_or_else(|| anyhow::anyhow!("conexão não encontrada: {name}"))?;
            let result = client.test_connection(&connection.input()).await?;
            if cli.json {
                print_json(&result)?;
                // Com o JSON na saída padrão, quem diz ao script que falhou é o código de saída.
                if result["ok"] != true {
                    return Ok(ExitCode::FAILURE);
                }
            } else if result["ok"] == true {
                for tool in result["tools"].as_array().into_iter().flatten() {
                    let read = if tool["read_only"] == true { "leitura" } else { "escrita" };
                    println!("{}  ({read})", tool["name"].as_str().unwrap_or("?"));
                }
            } else {
                bail!("{}", result["error"].as_str().unwrap_or("falhou"));
            }
        }
        Command::Skills { action: None } => {
            client.ensure_daemon().await?;
            let list = client.skills().await?;
            if cli.json {
                print_json(&list)?;
            } else if list.is_empty() {
                println!("nenhuma skill (av skills import, ou Configurações → Skills no app)");
            } else {
                for skill in &list {
                    println!("{}", render::skill_line(skill));
                }
            }
        }
        Command::Skills { action: Some(SkillsAction::Import { names, all }) } => {
            client.ensure_daemon().await?;
            let candidates = client.skill_candidates().await?;
            if names.is_empty() && !all {
                if cli.json {
                    print_json(&candidates)?;
                } else if candidates.is_empty() {
                    println!("nenhuma skill achada nas pastas das CLIs");
                } else {
                    for c in &candidates {
                        println!("{}", render::skill_candidate_line(c));
                    }
                    eprintln!("importe com: av skills import <nome>... (ou --all)");
                }
                return Ok(ExitCode::SUCCESS);
            }
            let mut done = std::collections::HashSet::new();
            // Nova, ou importada daqui e sem edição desde então: importar não perde nada.
            let safe = |c: &&av_core::skills::SkillCandidate| {
                c.error.is_none() && matches!(c.status, av_core::skills::CandidateStatus::New | av_core::skills::CandidateStatus::Updated)
            };
            let mut failed = false;
            for name in args::missing(&names, |n| candidates.iter().filter(safe).any(|c| c.name == n)) {
                let found: Vec<_> = candidates.iter().filter(|c| c.name == *name).collect();
                let same = found.iter().any(|c| c.error.is_none() && c.status == av_core::skills::CandidateStatus::Same);
                let why = match found.first() {
                    None => "nenhuma CLI tem uma skill com esse nome (veja `av skills import`)".to_owned(),
                    Some(_) if same => "já está na biblioteca, igual".to_owned(),
                    Some(c) => c.error.clone().unwrap_or_else(|| "a biblioteca tem outra com esse nome; importe pelo app para escolher qual fica".into()),
                };
                eprintln!("{name}: {why}");
                failed |= !same;
            }
            for c in candidates.iter().filter(safe) {
                if (!all && !names.contains(&c.name)) || !done.insert(c.name.clone()) {
                    continue;
                }
                match client.import_skill(&c.origin, &c.name).await {
                    Ok(skill) => eprintln!("importada: {}", render::skill_line(&skill)),
                    Err(e) => {
                        eprintln!("{}: {e:#}", c.name);
                        failed = true;
                    }
                }
            }
            if failed {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Favorites { action } => {
            let current = client.favorite_prompts().await?;
            let list = match action {
                None => current,
                Some(FavoritesAction::Add { text }) => {
                    let mut list = current;
                    list.push(text.join(" "));
                    client.set_favorite_prompts(&list).await?
                }
                Some(FavoritesAction::Rm { number }) => {
                    let list = without_favorite(current, number)?;
                    client.set_favorite_prompts(&list).await?
                }
            };
            if cli.json {
                print_json(&list)?;
            } else {
                print!("{}", render::favorites_text(&list));
            }
        }
        Command::Preferences { action } => {
            match action {
                None => {}
                Some(PreferencesAction::Add { text }) => drop(client.add_preference(&text.join(" ")).await?),
                Some(PreferencesAction::Rm { number }) => {
                    let list = client.preferences().await?;
                    let found = number.checked_sub(1).and_then(|at| list.get(at));
                    client.remove_preference(found.with_context(|| format!("não há preferência número {number} (a lista tem {})", list.len()))?.id).await?;
                }
            }
            let list = client.preferences().await?;
            if cli.json {
                print_json(&list)?;
            } else {
                print!("{}", render::preferences_text(&list));
            }
        }
        Command::Config { action: ConfigAction::Import { file } } => {
            let text = if file.as_os_str() == "-" {
                std::io::read_to_string(std::io::stdin()).context("não deu para ler a entrada padrão")?
            } else {
                std::fs::read_to_string(&file).with_context(|| format!("não deu para ler {}", file.display()))?
            };
            // Valida aqui para o erro apontar o arquivo, e não vir como um 422 sem explicação.
            let bundle: av_core::bundle::Bundle = serde_json::from_str(&text)
                .with_context(|| format!("{} não é um arquivo de `av config export`", file.display()))?;
            let report = client.config_import(&serde_json::to_value(bundle)?).await?;
            if cli.json {
                print_json(&report)?;
            } else {
                print!("{}", render::import_text(&report));
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Fixa ou desafixa a tarefa.
/// Espera o job terminar, com o andamento no terminal. Ctrl+C o cancela.
async fn follow_job(client: &Client, mut job: av_core::jobs::Job) -> anyhow::Result<av_core::jobs::Job> {
    use av_core::jobs::JobStatus;
    use std::io::{IsTerminal, Write};
    let live = std::io::stderr().is_terminal();
    let mut interrupt = std::pin::pin!(tokio::signal::ctrl_c());
    let mut cancelled = false;
    while job.status == JobStatus::Running {
        tokio::select! {
            _ = &mut interrupt, if !cancelled => {
                cancelled = true;
                client.cancel_job(job.id).await?;
            }
            () = tokio::time::sleep(std::time::Duration::from_millis(300)) => {}
        }
        job = client.job(job.id).await?;
        if let Some(progress) = job.progress.as_ref().filter(|_| live) {
            eprint!("\r{}%  ", progress.step * 100 / progress.total.max(1));
            std::io::stderr().flush().ok();
        }
    }
    if live && job.progress.is_some() {
        eprint!("\r      \r");
    }
    match job.status {
        JobStatus::Done => Ok(job),
        JobStatus::Cancelled => bail!("cancelado"),
        _ => bail!("{}", job.error.unwrap_or_else(|| "a operação falhou".into())),
    }
}

async fn pin(client: &Client, id: &str, pinned: bool, json: bool) -> anyhow::Result<()> {
    let id = client.resolve(id).await?;
    let task = client.annotate(id, Some(pinned), None, None).await?;
    if json {
        print_json(&task)
    } else {
        println!("{} {}", render::short(id), if pinned { "fixada 📌" } else { "desafixada" });
        Ok(())
    }
}

/// Imprime o histórico (com `tail`, só o fim dele) e segue ao vivo até o status final. Sai com erro se a tarefa falhar.
async fn follow_task(client: &Client, id: uuid::Uuid, tail: Option<usize>) -> anyhow::Result<ExitCode> {
    let status = client.follow(id, tail, render::event).await?;
    Ok(exit_for(status))
}

/// A execução de workflow que um agendamento abriu; com `wait`, até ela acabar. O que ela pergunta se responde no app.
async fn follow_workflow(client: &Client, mut run: av_core::workflows::WorkflowRun, wait: bool, json: bool) -> anyhow::Result<ExitCode> {
    use av_core::workflows::WorkflowRunStatus;
    let show = |run: &av_core::workflows::WorkflowRun| -> anyhow::Result<()> {
        if json {
            return print_json(run);
        }
        println!("{}", render::workflow_opened(run, color()));
        Ok(())
    };
    show(&run)?;
    while wait && !run.status.is_finished() {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let before = run.status;
        run = client.workflow_run(run.id).await?;
        if run.status != before {
            show(&run)?;
        }
    }
    let failed = matches!(run.status, WorkflowRunStatus::Failed | WorkflowRunStatus::Cancelled);
    Ok(if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS })
}

/// Como `follow_task`, mas em JSONL: um evento por linha, até a tarefa terminar.
async fn follow_jsonl(client: &Client, id: uuid::Uuid, tail: Option<usize>) -> anyhow::Result<ExitCode> {
    let status = client
        .follow(id, tail, |ev| match serde_json::to_string(ev) {
            Ok(line) => println!("{line}"),
            Err(e) => eprintln!("erro: {e}"),
        })
        .await?;
    Ok(exit_for(status))
}

fn exit_for(status: TaskStatus) -> ExitCode {
    if status.succeeded() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn csv_separator(value: &str) -> Result<char, String> {
    match value {
        "," => Ok(','),
        ";" => Ok(';'),
        _ => Err("use `,` ou `;`".into()),
    }
}

/// `av daemon logs`: o fim do log e, com `follow`, o que chegar. O que não é registro vai no stderr, para o stdout ser só o log.
async fn daemon_logs(file: Option<String>, filter: Filter, follow: bool, json: bool) -> anyhow::Result<()> {
    use av_daemon::logging::{self, read};
    let dir = logging::dir();
    let names = file.as_deref().map_or(vec![logging::APP, logging::DAEMON], |name| vec![name]);
    let paths: Vec<_> = names.iter().map(|name| logging::file_in(&dir, name)).collect();
    if !follow && !paths.iter().any(|path| path.exists()) {
        anyhow::bail!("ainda não há log em {}", dir.display());
    }
    let print = |entry: &read::Entry| -> anyhow::Result<()> {
        if json {
            println!("{}", serde_json::to_string(entry)?);
        } else {
            render::out(&render::log_entry(entry));
        }
        Ok(())
    };
    paths.iter().filter(|path| path.exists()).for_each(|path| eprintln!("{}", path.display()));
    // Antes de ler: o que chegar no meio aparece duas vezes, em vez de sumir.
    let mut new: Vec<_> = paths.iter().map(|path| read::Follow::from_end(path)).collect();
    let entries = match &paths[..] {
        [path] => read::tail(path, &filter),
        _ => read::tail_both(&dir, &filter),
    };
    if entries.is_empty() {
        eprintln!("nenhum registro com esses filtros");
    }
    if json && !follow {
        return print_json(&entries);
    }
    entries.iter().try_for_each(print)?;
    if !follow {
        return Ok(());
    }
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let mut arrived: Vec<_> = new.iter_mut().flat_map(|file| file.read_new()).collect();
        arrived.sort_by_key(|entry| entry.at);
        arrived.iter().filter(|entry| filter.accepts(entry)).try_for_each(print)?;
    }
}

fn print_json(value: &impl serde::Serialize) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

/// Tira o favorito de número `number` (contado a partir de 1, como na listagem).
fn without_favorite(mut list: Vec<String>, number: usize) -> anyhow::Result<Vec<String>> {
    if number == 0 || number > list.len() {
        bail!("não há favorito número {number} (a lista tem {})", list.len());
    }
    list.remove(number - 1);
    Ok(list)
}

/// Espera a entrada padrão fechar (`av daemon --exit-on-eof`). A leitura fica numa thread própria, fora
/// do pool do tokio: uma leitura bloqueada ali seguraria a saída do processo quando o daemon para por
/// outro motivo.
async fn stdin_closed() {
    let (closed, wait) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
        let _ = closed.send(());
    });
    let _ = wait.await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_o_leitor_que_fechou_silencia_a_saida() {
        let failed = |code: &str| format!("failed printing to stdout: falha (os error {code})");
        assert!(closed_stdout(&failed(if cfg!(windows) { "232" } else { "32" })));
        // Disco cheio: 28 no Unix e 112 no Windows.
        assert!(!closed_stdout(&failed("28")) && !closed_stdout(&failed("112")) && !closed_stdout("outro panic (os error 32)"));
    }


    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("av").chain(args.iter().copied())).and_then(Cli::normalized)
    }

    #[test]
    fn diff_aceita_stat_e_json_em_qualquer_posicao() {
        let cli = parse(&["diff", "1f81", "--stat", "--json"]).unwrap();
        assert!(cli.json);
        assert!(matches!(cli.command, Command::Diff { ref id, stat: true, .. } if id == "1f81"));

        let cli = parse(&["--json", "diff", "1f81"]).unwrap();
        assert!(cli.json);
        assert!(matches!(cli.command, Command::Diff { stat: false, patch: false, .. }));
        let cli = Cli::try_parse_from(["av", "diff", "1f81", "--patch"]).unwrap();
        assert!(matches!(cli.command, Command::Diff { patch: true, .. }));
        assert!(Cli::try_parse_from(["av", "diff", "1f81", "--patch", "--stat"]).is_err());
    }

    #[test]
    fn label_devolve_as_opcoes_que_vieram_depois_das_etiquetas() {
        for extra in [&["--addr", "127.0.0.1:7999"][..], &["--addr=127.0.0.1:7999"]] {
            let cli = parse(&[&["label", "1f81", "+bug", "-refactor"], extra, &["--json"]].concat()).unwrap();
            assert_eq!((cli.addr.as_str(), cli.json), ("127.0.0.1:7999", true));
            assert!(matches!(cli.command, Command::Label { ref labels, .. } if labels == &["+bug", "-refactor"]));
        }
        assert!(parse(&["label", "1f81", "+bug", "--addr"]).is_err());
        let kind = |args: &[&str]| parse(args).err().expect("recusado").kind();
        assert_eq!(kind(&["label", "1f81", "bug", "--help"]), clap::error::ErrorKind::DisplayHelp);
        assert_eq!(kind(&["label", "1f81", "--clera"]), clap::error::ErrorKind::UnknownArgument);
        assert_eq!(kind(&["label", "1f81", "bug", "--clera"]), clap::error::ErrorKind::UnknownArgument);
    }

    #[test]
    fn run_aceita_os_modos() {
        let mode_of = |args: &[&str]| match parse(args).unwrap().command {
            Command::Run { mode, .. } => mode,
            _ => panic!("não é run"),
        };
        assert_eq!(mode_of(&["run", "claude", "x"]), None);
        assert_eq!(mode_of(&["run", "claude", "x", "--mode", "direct"]), Some(mode::Mode::Direct));
        assert_eq!(mode_of(&["run", "claude", "x", "--mode", "review"]), Some(mode::Mode::Review));
        assert_eq!(mode_of(&["run", "claude", "x", "--mode", "coordinated"]), Some(mode::Mode::Coordinated));
        assert!(parse(&["run", "claude", "x", "--mode", "turbo"]).is_err());
    }

    #[test]
    fn export_aceita_arquivo_e_filtros() {
        let cli = parse(&["export", "ab", "-o", "x.md", "--no-tools", "--thinking"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Export { ref id, output: Some(_), no_tools: true, thinking: true } if id == "ab"
        ));
    }

    #[test]
    fn ps_aceita_csv_com_separador() {
        let cli = parse(&["ps", "-a", "--csv", "--sep", ";"]).unwrap();
        assert!(matches!(cli.command, Command::Ps { csv: true, ref sep, .. } if sep == ";"));
        assert!(parse(&["ps", "--sep", ";"]).is_err(), "--sep exige --csv");
        assert!(parse(&["ps", "--csv", "--sep", "|"]).is_err());
    }

    #[test]
    fn prune_tem_padroes_seguros() {
        let cli = parse(&["prune"]).unwrap();
        assert!(matches!(cli.command, Command::Prune { days: 30, include_review: false, dry_run: false }));
        let cli = parse(&["prune", "-d", "7", "-n", "--include-review"]).unwrap();
        assert!(matches!(cli.command, Command::Prune { days: 7, include_review: true, dry_run: true }));
    }

    #[test]
    fn merge_discard_e_tree_exigem_id() {
        assert!(matches!(parse(&["merge", "ab"]).unwrap().command, Command::Merge { ref id } if id == "ab"));
        assert!(matches!(parse(&["discard", "ab"]).unwrap().command, Command::Discard { ref id } if id == "ab"));
        assert!(matches!(parse(&["tree", "ab"]).unwrap().command, Command::Tree { ref id } if id == "ab"));
        for cmd in ["merge", "discard", "tree", "diff"] {
            assert!(parse(&[cmd]).is_err(), "`av {cmd}` sem id deveria falhar");
        }
    }

    #[test]
    fn json_vale_em_ps_show_e_logs() {
        let cli = parse(&["ps", "-a", "--json"]).unwrap();
        assert!(cli.json && matches!(cli.command, Command::Ps { all: true, .. }));
        assert!(parse(&["show", "ab", "--json"]).unwrap().json);
        let cli = parse(&["logs", "ab", "-f", "--json"]).unwrap();
        assert!(cli.json && matches!(cli.command, Command::Logs { follow: true, .. }));
        let cli = Cli::try_parse_from(["av", "logs", "1f81", "--since", "10m", "--only", "tool,error"]).unwrap();
        assert!(matches!(cli.command, Command::Logs { since: Some(600), ref only, .. } if only.len() == 2));
        assert!(Cli::try_parse_from(["av", "logs", "1f81", "-f", "--since", "10m"]).is_err());
        assert!(Cli::try_parse_from(["av", "logs", "1f81", "--only", "nada"]).is_err());
        assert!(!parse(&["logs", "ab"]).unwrap().json);
    }

    #[test]
    fn watch_aceita_todas_limite_e_json() {
        assert!(matches!(parse(&["watch"]).unwrap().command, Command::Watch { all: false, limit: 20 }));
        let cli = parse(&["watch", "-a", "-n", "5", "--json"]).unwrap();
        assert!(cli.json && matches!(cli.command, Command::Watch { all: true, limit: 5 }));
    }

    #[test]
    fn usage_tem_padroes_e_valida_dias_e_agrupamento() {
        let cli = parse(&["usage"]).unwrap();
        assert!(matches!(cli.command, Command::Usage { days: 30, by: render::UsageBy::Project, csv: false, .. }));
        let cli = parse(&["usage", "-d", "7", "--by", "model", "--json"]).unwrap();
        assert!(cli.json && matches!(cli.command, Command::Usage { days: 7, by: render::UsageBy::Model, .. }));
        let cli = parse(&["usage", "--by", "agent"]).unwrap();
        assert!(matches!(cli.command, Command::Usage { by: render::UsageBy::Agent, .. }));
        assert!(parse(&["usage", "-d", "0"]).is_err());
        assert!(parse(&["usage", "-d", "400"]).is_err());
        assert!(parse(&["usage", "--by", "dia"]).is_err());
        assert!(matches!(parse(&["usage", "--source", "sessions"]).unwrap().command, Command::Usage { source, .. } if source == "sessions"));
        assert!(parse(&["usage", "--source", "nada"]).is_err());
    }

    #[test]
    fn usage_csv_aceita_separador_virgula_ou_ponto_e_virgula() {
        let cli = parse(&["usage", "--csv"]).unwrap();
        assert!(matches!(cli.command, Command::Usage { csv: true, sep: ',', .. }));
        let cli = parse(&["usage", "--csv", "--sep", ";", "-d", "7"]).unwrap();
        assert!(matches!(cli.command, Command::Usage { days: 7, csv: true, sep: ';', .. }));
        assert!(parse(&["usage", "--sep", ";"]).is_err());
        assert!(parse(&["usage", "--csv", "--sep", "|"]).is_err());
        assert!(parse(&["usage", "--csv", "--by", "agent"]).is_err());
        assert!(parse(&["usage", "--csv", "--json"]).is_err());
    }

    #[test]
    fn bot_lista_pede_e_mostra_execucoes() {
        assert!(matches!(parse(&["bot", "ls", "--json"]).unwrap().command, Command::Bot { action: BotAction::Ls }));
        let cli = parse(&["bot", "run", "revisor", "revise", "o", "PR", "12", "--project", "web", "--wait"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Bot { action: BotAction::Run { ref bot, ref prompt, project: Some(ref p), wait: true } }
                if bot == "revisor" && prompt.join(" ") == "revise o PR 12" && p == "web"
        ));
        // Sem pedido, o bot cumpre a missão; `-f`/`--follow` também acompanham.
        let cli = parse(&["bot", "run", "ab12", "-f"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Bot { action: BotAction::Run { ref prompt, project: None, wait: true, .. } } if prompt.is_empty()
        ));
        assert!(matches!(
            parse(&["bot", "run", "x", "--follow", "-p", "."]).unwrap().command,
            Command::Bot { action: BotAction::Run { wait: true, project: Some(_), .. } }
        ));
        assert!(parse(&["bot", "run"]).is_err());
        assert!(matches!(
            parse(&["bot", "runs", "revisor", "-n", "5"]).unwrap().command,
            Command::Bot { action: BotAction::Runs { ref bot, limit: 5 } } if bot == "revisor"
        ));
        assert!(matches!(parse(&["bot", "runs", "revisor"]).unwrap().command, Command::Bot { action: BotAction::Runs { limit: 20, .. } }));
        assert!(parse(&["bot", "runs", "revisor", "-n", "0"]).is_err());
        assert!(parse(&["bot", "runs", "revisor", "-n", "201"]).is_err());
        assert!(parse(&["bot"]).is_err());
    }

    #[test]
    fn schedule_lista_roda_liga_e_desliga() {
        assert!(matches!(parse(&["schedule", "ls"]).unwrap().command, Command::Schedule { action: ScheduleAction::Ls }));
        assert!(matches!(
            parse(&["schedule", "run", "relatorio", "-w"]).unwrap().command,
            Command::Schedule { action: ScheduleAction::Run { ref schedule, wait: true } } if schedule == "relatorio"
        ));
        assert!(matches!(
            parse(&["schedule", "on", "ab12"]).unwrap().command,
            Command::Schedule { action: ScheduleAction::On { ref schedule } } if schedule == "ab12"
        ));
        assert!(matches!(
            parse(&["schedule", "off", "Relatório", "--json"]).unwrap().command,
            Command::Schedule { action: ScheduleAction::Off { .. } }
        ));
        assert!(parse(&["schedule", "on"]).is_err());
        assert!(parse(&["schedule", "toggle", "x"]).is_err());
    }

    #[test]
    fn workflow_e_answer_entendem_entradas_projeto_e_pergunta() {
        use crate::workflow::WorkflowAction;
        assert!(matches!(
            parse(&["workflow", "run", "revisar", "alvo=main", "foco=a=b", "-C", "loja", "-w"]).unwrap().command,
            Command::Workflow { action: WorkflowAction::Run { ref workflow, ref inputs, ref project, wait: true } }
                if workflow == "revisar" && project == "loja" && inputs[1] == ("foco".to_owned(), "a=b".to_owned())
        ));
        assert!(parse(&["workflow", "run", "revisar", "alvo"]).is_err());
        assert!(matches!(
            parse(&["workflow", "runs", "--open", "--json"]).unwrap().command,
            Command::Workflow { action: WorkflowAction::Runs { project: None, open: true, limit: 20 } }
        ));
        assert!(matches!(parse(&["answer", "ab"]).unwrap().command, Command::Answer { ref answer, question: None, .. } if answer.is_empty()));
        assert!(matches!(
            parse(&["answer", "ab", "-q", "2", "só", "depois"]).unwrap().command,
            Command::Answer { ref answer, question: Some(2), .. } if answer.join(" ") == "só depois"
        ));
    }

    #[test]
    fn pin_unpin_e_note_aceitam_id_texto_e_clear() {
        assert!(matches!(parse(&["pin", "ab"]).unwrap().command, Command::Pin { ref id } if id == "ab"));
        assert!(matches!(parse(&["unpin", "ab", "--json"]).unwrap().command, Command::Unpin { .. }));
        let cli = parse(&["note", "ab", "falta", "o", "teste"]).unwrap();
        assert!(matches!(cli.command, Command::Note { ref text, clear: false, .. } if text.join(" ") == "falta o teste"));
        assert!(matches!(parse(&["note", "ab"]).unwrap().command, Command::Note { ref text, clear: false, .. } if text.is_empty()));
        assert!(matches!(parse(&["note", "ab", "--clear"]).unwrap().command, Command::Note { clear: true, .. }));
        assert!(parse(&["note", "ab", "texto", "--clear"]).is_err());
        assert!(parse(&["pin"]).is_err());
    }

    #[test]
    fn label_aceita_sinais_de_mais_e_menos() {
        let cli = parse(&["label", "ab", "+bug", "-refactor", "sprint-12", "--json"]).unwrap();
        assert!(cli.json);
        assert!(matches!(
            cli.command,
            Command::Label { ref id, ref labels, clear: false } if id == "ab" && labels == &["+bug", "-refactor", "sprint-12"]
        ));
        assert!(matches!(parse(&["label", "ab"]).unwrap().command, Command::Label { ref labels, .. } if labels.is_empty()));
        assert!(matches!(parse(&["label", "ab", "--clear"]).unwrap().command, Command::Label { clear: true, .. }));
    }

    #[test]
    fn ps_filtra_por_etiqueta() {
        let cli = parse(&["ps", "-a", "--label", "bug"]).unwrap();
        assert!(matches!(cli.command, Command::Ps { all: true, label: Some(ref l), .. } if l == "bug"));
        assert!(matches!(parse(&["ps"]).unwrap().command, Command::Ps { label: None, .. }));
    }

    #[test]
    fn ps_combina_os_filtros_e_recusa_valor_invalido() {
        let cli = parse(&["ps", "-a", "--project", ".", "--agent", "claude", "--status", "failed", "--label", "Bug"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Ps {
                all: true,
                project: Some(ref p),
                agent: Some(AgentKind::ClaudeCode),
                status: Some(TaskStatus::Failed),
                label: Some(ref l),
                ..
            } if p == "." && l == "bug"
        ));
        let error = |args: &[&str]| parse(args).err().expect("recusado").to_string();
        assert!(error(&["ps", "--status", "done"]).contains("completed"));
        assert!(error(&["ps", "--agent", "gemini"]).contains("claude, codex, omp ou agy"));
        assert!(error(&["ps", "--label", ""]).contains("vazia"));
    }

    #[test]
    fn logs_combina_a_cauda_com_filtros_e_follow() {
        let tail_of = |args: &[&str]| match parse(args).unwrap().command {
            Command::Logs { tail, .. } => tail,
            _ => panic!("não é logs"),
        };
        assert_eq!(tail_of(&["logs", "ab"]), None);
        assert_eq!(tail_of(&["logs", "ab", "-n", "20"]), Some(20));
        assert_eq!(tail_of(&["logs", "ab", "--tail", "5", "-f"]), Some(5));
        assert_eq!(tail_of(&["logs", "ab", "-n", "5", "--since", "10m", "--only", "error"]), Some(5));
        for bad in [&["-n", "0"][..], &["-n", "1001"], &["-n", "5", "-f", "--only", "error"], &["-n", "5", "-f", "--since", "10m"]] {
            assert!(parse(&[&["logs", "ab"], bad].concat()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn run_aceita_espera_agenda_e_outras_clis() {
        let cli = parse(&["run", "claude", "corrige", "o", "login", "--after", "ab12", "--at", "22:00", "--daily"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Run { after: Some(ref a), at: Some(ref t), daily: true, ref also, .. }
                if a == "ab12" && t == "22:00" && also.is_empty()
        ));
        let cli = parse(&["run", "claude", "faz", "x", "--also", "codex,omp"]).unwrap();
        assert!(matches!(cli.command, Command::Run { ref also, .. } if also == &[AgentKind::Codex, AgentKind::Omp]));
        // --daily sem horário, CLI desconhecida e --follow com várias tarefas são recusados.
        assert!(parse(&["run", "claude", "x", "--daily"]).is_err());
        assert!(parse(&["run", "claude", "x", "--also", "gemini"]).is_err());
        assert!(parse(&["run", "claude", "x", "--also", "codex", "-f"]).is_err());
    }

    #[test]
    fn comment_e_config_import_export() {
        let cli = parse(&["comment", "ab", "pronto", "para", "revisão"]).unwrap();
        assert!(matches!(cli.command, Command::Comment { ref text, .. } if text.len() == 3));
        assert!(matches!(parse(&["comment", "ab"]).unwrap().command, Command::Comment { ref text, .. } if text.is_empty()));
        assert!(matches!(parse(&["source-state", "ab"]).unwrap().command, Command::SourceState { state: None, .. }));
        assert!(matches!(
            parse(&["source-state", "ab", "closed"]).unwrap().command,
            Command::SourceState { state: Some(ref s), .. } if s == "closed"
        ));
        assert!(matches!(
            parse(&["config", "export"]).unwrap().command,
            Command::Config { action: ConfigAction::Export { output: None } }
        ));
        let cli = parse(&["config", "import", "av.json", "--json"]).unwrap();
        assert!(cli.json);
        assert!(matches!(cli.command, Command::Config { action: ConfigAction::Import { ref file } } if file.as_os_str() == "av.json"));
        assert!(parse(&["config", "import"]).is_err());
        assert!(parse(&["config"]).is_err());
    }

    #[test]
    fn daemon_para_no_fim_da_entrada_so_com_a_opcao() {
        assert!(matches!(parse(&["daemon"]).unwrap().command, Command::Daemon { exit_on_eof: false, action: None }));
        assert!(matches!(
            parse(&["daemon", "--exit-on-eof"]).unwrap().command,
            Command::Daemon { exit_on_eof: true, action: None }
        ));
    }

    #[test]
    fn daemon_stop_status_e_restart() {
        assert!(matches!(parse(&["daemon", "stop"]).unwrap().command, Command::Daemon { action: Some(DaemonAction::Stop), .. }));
        let cli = parse(&["daemon", "status", "--json"]).unwrap();
        assert!(cli.json);
        assert!(matches!(cli.command, Command::Daemon { action: Some(DaemonAction::Status), .. }));
        assert!(matches!(parse(&["daemon", "logs", "--file", "cef", "--level", "warn", "-f"]).unwrap().command, Command::Daemon { action: Some(DaemonAction::Logs { follow: true, .. }), .. }));
        assert!(parse(&["daemon", "logs", "--file", "../token"]).is_err(), "só os arquivos da pasta dos logs");
        assert!(parse(&["daemon", "logs", "--level", "tudo"]).is_err());
        for action in ["enable", "disable", "status"] {
            assert!(matches!(parse(&["daemon", "autostart", action]).unwrap().command, Command::Daemon { action: Some(DaemonAction::Autostart { .. }), .. }));
        }
        assert!(parse(&["daemon", "autostart"]).is_err());
        assert!(matches!(parse(&["daemon", "restart"]).unwrap().command, Command::Daemon { action: Some(DaemonAction::Restart), .. }));
        // A opção só vale para subir em primeiro plano.
        assert!(parse(&["daemon", "--exit-on-eof", "stop"]).is_err());
    }

    #[test]
    fn token_show_e_rotate() {
        assert!(matches!(parse(&["token", "show"]).unwrap().command, Command::Token { action: TokenAction::Show }));
        assert!(matches!(parse(&["token", "rotate"]).unwrap().command, Command::Token { action: TokenAction::Rotate }));
        assert!(parse(&["token"]).is_err());
    }

    #[test]
    fn token_create_list_e_revoke() {
        let cli = parse(&["token", "create", "ci", "--scope", "tasks:read", "--scope", "events:read"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Token { action: TokenAction::Create { ref name, ref scopes } }
                if name == "ci" && scopes == &["tasks:read", "events:read"]
        ));
        assert!(parse(&["token", "create", "ci"]).is_err(), "sem escopo");
        assert!(matches!(parse(&["token", "list"]).unwrap().command, Command::Token { action: TokenAction::List }));
        let cli = parse(&["token", "revoke", "1f8"]).unwrap();
        assert!(matches!(cli.command, Command::Token { action: TokenAction::Revoke { ref id } } if id == "1f8"));
    }

    #[test]
    fn favorites_lista_acrescenta_e_tira() {
        let cli = parse(&["favorites", "--json"]).unwrap();
        assert!(cli.json);
        assert!(matches!(cli.command, Command::Favorites { action: None }));
        assert!(matches!(
            parse(&["favorites", "add", "rode", "os", "testes"]).unwrap().command,
            Command::Favorites { action: Some(FavoritesAction::Add { ref text }) } if text.join(" ") == "rode os testes"
        ));
        assert!(matches!(
            parse(&["favorites", "rm", "2"]).unwrap().command,
            Command::Favorites { action: Some(FavoritesAction::Rm { number: 2 }) }
        ));
        assert!(parse(&["favorites", "add"]).is_err());
        assert!(parse(&["favorites", "rm", "dois"]).is_err());
        assert!(matches!(parse(&["preferences"]).unwrap().command, Command::Preferences { action: None }));
        assert!(matches!(
            parse(&["preferences", "add", "PR", "com", "imagens"]).unwrap().command,
            Command::Preferences { action: Some(PreferencesAction::Add { ref text }) } if text.join(" ") == "PR com imagens"
        ));
        assert!(parse(&["preferences", "rm"]).is_err());
    }

    #[test]
    fn tirar_favorito_usa_o_numero_da_listagem() {
        let list = vec!["a".to_string(), "b".into(), "c".into()];
        assert_eq!(without_favorite(list.clone(), 2).unwrap(), vec!["a", "c"]);
        assert!(without_favorite(list.clone(), 0).is_err());
        assert!(without_favorite(list, 4).is_err());
    }

    #[test]
    fn machine_le_os_subcomandos() {
        use machine::MachineAction;
        let machine = |args: &[&str]| match parse(args).unwrap().command {
            Command::Machine { action } => action,
            _ => panic!("{args:?}"),
        };
        assert!(matches!(machine(&["machine", "join", "-"]), MachineAction::Join { invite } if invite == "-"));
        // O `--addr` é global, o do daemon: o endereço do convite tem outro nome, e um não entra no lugar do outro.
        let cli = parse(&["--addr", "127.0.0.1:9", "machine", "invite", "--host", "10.0.0.2:7318"]).unwrap();
        assert_eq!(cli.addr, "127.0.0.1:9");
        assert!(matches!(cli.command, Command::Machine { action: MachineAction::Invite { host: Some(host) } } if host == "10.0.0.2:7318"));
        assert!(matches!(machine(&["machine", "invite"]), MachineAction::Invite { host: None }));
        assert!(matches!(machine(&["machine", "status"]), MachineAction::Status { machine: None }));
        assert!(matches!(machine(&["machine", "leave"]), MachineAction::Leave));
        let MachineAction::Share { project, allow, full } = machine(&["machine", "share", ".", "--allow", "talk,publish", "--full"]) else { panic!() };
        assert_eq!((project.as_str(), allow.as_slice(), full), (".", &[machine::Allow::Talk, machine::Allow::Publish][..], true));
        assert!(matches!(machine(&["machine", "share", "api"]), MachineAction::Share { allow, full: false, .. } if allow.is_empty()));
        assert!(parse(&["machine", "share", "api", "--allow", "tudo"]).is_err());
        assert!(parse(&["machine", "join"]).is_err() && parse(&["machine", "remove"]).is_err());
    }

    #[test]
    fn remote_pede_a_autonomia_e_a_decisao_do_envio_sem_resposta() {
        use remote::RemoteCommand;
        let cli = parse(&["remote", "run", "servidor", "site", "conserte", "o", "menu", "-a", "read-only"]).unwrap();
        assert!(matches!(cli.command, Command::Remote { command: RemoteCommand::Run { autonomy: Autonomy::ReadOnly, ref prompt, .. } } if prompt.len() == 3));
        assert!(parse(&["remote", "run", "servidor", "site", "p"]).is_err(), "quem pede diz a autonomia");
        assert!(parse(&["remote", "run", "servidor", "site", "p", "-a", "full", "--base", "abc"]).is_err(), "só com worktree");
        assert!(parse(&["remote", "resolve", "ab"]).is_err() && parse(&["remote", "resolve", "ab", "--resend", "--close"]).is_err());
        assert!(parse(&["remote", "resolve", "ab", "--close"]).is_ok());
        assert!(matches!(parse(&["remote", "logs", "ab", "-f"]).unwrap().command, Command::Remote { command: RemoteCommand::Logs { follow: true, .. } }));
    }

    #[test]
    fn definicao_da_cli_e_valida() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }

    /// A skill ensina comandos que o agent vai rodar ao pé da letra.
    #[test]
    fn a_skill_de_plugins_cita_comandos_que_existem() {
        use clap::CommandFactory;
        let text = av_core::cli_skill::PLUGIN.text();
        let commands: Vec<&str> = text.split('`').filter(|code| code.starts_with("av plugin ")).collect();
        assert!(commands.len() >= 6, "{commands:?}");
        let cli = Cli::command();
        let plugin = cli.find_subcommand("plugin").unwrap();
        for command in commands {
            let mut words = command.split_whitespace().skip(2);
            let name = words.next().unwrap();
            let sub = plugin.find_subcommand(name).unwrap_or_else(|| panic!("{command}"));
            for flag in words.filter_map(|word| word.strip_prefix("--")) {
                assert!(sub.get_arguments().any(|arg| arg.get_long() == Some(flag)), "{command}: --{flag}");
            }
        }
        let parsed = Cli::try_parse_from(["av", "plugin", "new", "x", "--lang", "ts", "--contributes", "tools,screen,events,work-items", "--dir", "."]);
        assert!(parsed.is_ok());
        assert!(Cli::try_parse_from(["av", "mcp", "skill", "agent-vision-plugin"]).is_ok());
        assert!(Cli::try_parse_from(["av", "mcp", "skill", "outra"]).is_err());
    }
}
