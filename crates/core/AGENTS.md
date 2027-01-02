# `crates/core` (`av-core`)

Regras do domínio, adapters das CLIs, `Manager` e SQLite. **Cada módulo explica as próprias regras no `//!` do topo: leia antes de mexer.**

## Domínio e `ts-rs`

- `model.rs`: tipos do domínio (`TaskSpec`, `Task`, `EventKind`, `BusMessage`, `Project`, `Preset`...),
  serializados em `snake_case`. A tarefa e o agent ficam nele; o resto se divide por assunto em `model/` e sai
  reexportado, então importe sempre de `crate::model`.
- **Tipos do TypeScript gerados (`ts-rs`):** os tipos que a API devolve levam `#[derive(ts_rs::TS)]` e
  `#[ts(export, export_to = "core.ts")]`. Mudou um desses tipos? Rode `cargo bindings`, que regera
  `app/src/bindings/core.ts` inteiro, e commite o arquivo. O `cargo test` nunca grava ali: o teste
  `core_ts_em_dia` (`core_ts.rs`) só compara e falha, também no CI, se o arquivo estiver desatualizado.
  Um tipo novo que vai para o app ganha os dois atributos, e os tipos que ele usa também; não há lista a manter.
  `skip_serializing_if` só vira `?:` com `default` junto (sem `default`, use `#[ts(optional)]`);
  `serde_json::Value` leva `#[ts(type = "unknown")]`; nome diferente no TS usa `#[ts(rename = "...")]`.
  Só o core gera: os tipos do daemon e os de query string (`TaskFilter`, `SystemInfo`, `TerminalInfo`...)
  seguem à mão no `app/src/api.ts`.

## Adapters e sessão viva

- `adapters/`: um arquivo por CLI (o Claude Code é a pasta `adapters/claude/`, com o protocolo da sessão viva em
  `session.rs`), atrás do trait `Adapter` (regras no `//!` de `mod.rs`): o que é particular de um
  provider fica nele, e `Runner`, banco e app não perguntam qual é. Medida acumulada na sessão sai marcada em
  `Result.cumulative` e o `Runner` desconta pela `Task.meter`. Por CLI, `build_invocation` (argv e stdin a partir do `Turn`) e `parse_line` (JSONL da
  CLI em `EventKind`), com testes de linhas JSONL reais no fim do arquivo.
- `manager/live.rs` (ADR 0028): a sessão viva, um processo da CLI por tarefa mantido entre os turnos, no
  mapa `live` (trava folha, como `running`). O que muda de uma CLI para outra no meio do turno (entregar mensagem,
  encerrar comandos, soltar o agent de um comando, trocar o esforço) sai de `adapters/live.rs` (ADRs 0052 e 0061), e o teste `parity` compara as quatro. **Só o `Manager`
  escreve no stdin, e nunca duas mensagens sem um `result` entre elas**, fora o que entra no meio do turno (ADRs 0030 e 0073: no Claude Code ela só sai da fila quando o modelo a lê, e parar o turno a retira antes). Todo turno, também o que a
  CLI abre sozinha, passa por `start_turn` e por `close_turn`. A resposta do `initialize` (com a conta) nunca vai
  para log, evento ou banco. Ocupar, soltar, aquecer e fechar o processo: regras no `//!`.
  - **Pedidos da CLI:** só a pergunta do agent (`AskUserQuestion`) espera o usuário, em tarefa sem pai; o resto é negado
    na hora. Só o token mestre responde (`Manager::answer_permission`). **Todo pedido tem fim**, sempre com um
    `PermissionDecision`.
- `adapters/ops.rs` + `manager/session_ops.rs` (ADR 0059): os pedidos à sessão viva fora de um turno (servidores MCP, pergunta
  paralela, voltar, ramificar). **Voltar acha a mensagem ou recusa**, os arquivos vão antes da conversa, e o processo fecha
  depois. O payload de uma resposta só sai do `Actor` por `LiveHandle::query`, e o `initialize` nunca vai por ali.
- **Antigravity na sessão viva** (ADR 0057): a ponte `av agy-hub` (`crates/cli/src/agy_hub/`) sobe o `agy --hub` e traduz o que
  ele conta. **O hub ignora o `--settings`: as regras do só leitura vão em toda mensagem**, e o token dele nunca sai no
  argv, no log nem numa linha para o daemon.

## `Manager` e invariantes

`manager/`: o `Manager`, um `impl Manager` por assunto; as regras das tarefas estão no `//!` de `manager/mod.rs`:

- **A tarefa copia o preset, as instruções do projeto e as preferências do usuário no envio** (`prepare_spec`): editar um preset
  nunca muda tarefas existentes. As preferências (`preferences.rs`, ADR 0108) vão num bloco com marcas, que o reenvio troca. **Só o usuário
  as muda**: o que um agent propõe espera o clique em qualquer nível.
- Campos do usuário (`pinned`, `notes`, `labels`, `meta`, `chat`, `title`, `queue`, `source`, `related`, `links`, `commented_at`, `closed_at`, `dismissed_plan`) são gravados só por `Store::update_task`;
  quem grava o andamento (`Runner`, worktrees) usa `Store::save_task_state`. Campo novo desse tipo entra em
  `UserFields` (`store/tasks.rs`), e tarefa que já existe nunca é gravada com `Store::save_task`.
- `Task.status` é o estado do trabalho (ADR 0021): escolha entre `is_idle` (nenhum turno em andamento) e `is_settled`
  (trabalho acabou), e use `succeeded` em vez de comparar com `Completed`.
- Todo fim de turno passa por `Manager::close_turn`, e toda invocação de subtarefa por `Store::start_turn`
  (ADR 0022): fora deles a entrega ao pai se perde. A ordem das travas está no `//!` de `manager/mod.rs`.
- O `Runner` é uma task assíncrona: banco ali só por `store::off_runtime`.
- Quem confere o estado de uma tarefa e depois age (`send_message`, `delegate`) segura `Inner.claims`
  entre as duas coisas.

## Subsistemas do core

- `manager/hub.rs` (ADR 0020): delegação pelas sessões do terminal (`av mcp`). Teto por projeto em
  `settings` (sem escolha, `full`), mudado só com o token mestre. **Toda CLI aberta para um agent leva `adapters::TASK_ENV`** e abre por `process::spawn_agent` (no Windows,
  o job das tarefas, que o `av mcp` consulta), senão a tarefa alcança estas ferramentas pelo MCP do usuário.
- `work.rs` + `manager/work.rs`: o planejamento. O que o item aceita (`blocked`), o prompt de execução e o nível
  em que um tipo da fonte é trazido saem daqui; o app só mostra, não repita a regra lá.
- `workflows/` + `manager/workflows.rs` + `store/workflows.rs`: o motor de workflows (YAML em `<dados>/workflows`, gravado só
  pela pessoa em `manager/workflows/library.rs`; cada passo `agent` é uma tarefa comum). **Nenhuma integração tem nome ali**: o que é de fora é a ferramenta de um plugin (passo
  `tool`), pela porta `WorkflowSteps`, que o daemon atende em `workflow_steps.rs`. A execução guarda uma cópia do YAML, e só
  a pessoa responde uma confirmação. **O trabalho isolado segue as dependências** (`workflows/place.rs`, regra pura, e
  `manager/workflows/folders.rs`): o passo nunca cai na pasta do projeto no lugar da worktree que chegaria a ele.
- `chat_commands/` + `manager/chat_commands.rs` e `chat_commands.rs` do daemon (ADR 0125): os comandos da conversa (`/av:fix`). **Um comando é um workflow**,
  e só o usuário o roda. A execução trabalha na worktree da conversa (`WorkflowRun::base`), que para os passos é a pasta do projeto.
- `providers/review.rs` + `manager/review_checks.rs` (ADR 0125): os achados de plugins no diff. **Informam, e não travam o merge.**
- `providers/context.rs` + `manager/context_items.rs` (ADR 0128): os itens de plugins no `@`. O texto de toda referência é montado em `project_context.rs` do daemon, como dado.
- `manager/bots.rs` (ADR 0034): bots genéricos. **A execução de um bot é uma tarefa comum** (`bot_run`, com `meta`
  `bot.*`); com a autonomia do preset. **Nenhum evento dispara pelo passado**
  (a primeira volta só registra), execução de bot nunca dispara `task_failed`, o CI que falha seguido no mesmo PR para o gatilho (ADR 0107), e há teto por hora por bot
  (`AV_BOT_RUNS_PER_HOUR`). Vínculo em uso não se apaga (`link_in_use`). Meta `bot.*`/`schedule.*` e `client_ref`
  `bot:`/`schedule:` são só do daemon.
- `schedules.rs` + `manager/schedules.rs` + `store/schedules.rs` (ADR 0034): agendamentos do app (bot ou tarefa).
  O cálculo das datas é puro, na hora local recebida por parâmetro (teste o horário de verão); o disparo leva
  `client_ref` da hora marcada, para a queda do daemon não abrir duas tarefas.
- `app_settings.rs` + `manager/app_settings.rs` (ADR 0127): as preferências da interface e a foto de fundo. **O daemon não conhece os campos**: só junta os que
  vieram e avisa (`AppSettingsChanged`). Regra sobre um campo é do app.
- `manager/avatars.rs`: avatares de presets e bots. Imagem enviada só PNG, JPEG ou WebP, conferida pelos bytes,
  em `<dados>/avatars`; arte e ícone são do app (`app/src/assets/avatars`, `lib/avatars.ts`).
- `orchestration.rs`: a tabela `TOOLS` é a fonte única do JSON Schema do MCP e da extensão do Oh My Pi.
  O Antigravity, que só aceita MCP por arquivo, recebe o servidor pela pasta `<dados>/agy-mcp` (`--add-dir`), com a
  ponte stdio `av mcp task` (`crates/cli/src/mcp.rs`), que herda endereço e token do ambiente: nada de segredo no arquivo.
  Uma tarefa só alcança as próprias subtarefas; autonomia nunca maior que a do pai (`Manager::delegate`).
- **O que vem das subtarefas entra no turno** (ADR 0093, `manager/deliveries.rs`): resultado, aviso e achado (`report_finding`) passam por
  `Manager::with_mail`, nunca pela fila do usuário, e ficam `sending` até a CLI ler. Num pai parado, além do resultado, só o achado grave abre turno.
  O `send` a uma subtarefa rodando (ADR 0094) vai pela fila dela com `QueuedMessage::from`; o aviso entre irmãs é uma nota e nunca abre turno.
- `questions.rs` + `manager/questions.rs` (ADR 0053): as perguntas que o agent deixa para o usuário (`question_*`), guardadas na
  tarefa como a fila. **Nenhuma ferramenta responde**: só a rota do token mestre, e a resposta é uma mensagem comum.
- `turn_notes.rs` + `manager/turn_notes.rs` (ADR 0105): o que mudou em volta da conversa, contado ao agent junto da mensagem do usuário. **Nunca abre
  turno, e cada fato sai uma vez** (`Task::marks`). Aviso novo é um caso de `TurnNote`: o texto do modelo fica ali, e o do usuário, em `app/src/lib/turn-notes.ts`.
- `manager/limit_resume.rs` (ADR 0106): a conversa parada no limite do plano continua na mesma sessão. Desligada por padrão e **só com a hora da
  renovação conhecida**.
- `manager/waits.rs`: o que a tarefa ainda espera do usuário, para contar fora do app. **Nunca sai o comando, o caminho nem o argumento do que se pede**, e
  a linha `waiting` do feed só vai a quem a pede (`changes_with_waits`).
- `suggestions.rs` + `manager/suggestions.rs`: a tarefa sugerida (`suggest_task`) e o fecho (`wrap_up`). **Nenhuma ferramenta executa uma
  sugestão**: só a rota do token mestre. As opções destes três ficam em `manager/agent_helpers.rs`.
- `store/processes.rs` + `manager/leftovers.rs`: as CLIs que sobrevivem a uma queda do daemon no Linux. **Quem abre uma CLI para trabalhar
  na pasta de uma tarefa chama `note_process` logo depois**, e a subida encerra as anotadas antes de religar qualquer coisa.
- `store/watches.rs` + `manager/watches.rs` (ADR 0079 e 0107): as esperas (`watch*`), uma conversa avisada do fim de uma tarefa que não delegou ou de uma execução de workflow. **O banco
  decide que aconteceu, na transação do alvo, e a espera nunca muda o estado de quem espera.** Quem já respondeu e só espera um comando recebe o aviso pelo `Runner` (ADR 0113). O alvo passa pelo alcance (`Scope`), e o
  inexistente e o fora do alcance dão o mesmo erro.
- `manager/subtask_limits.rs` (ADR 0060): os limites de subtarefas e de esperas que mudam pelo app sem reiniciar (ambiente, depois
  banco, depois padrão). **Leia o limite por `Manager::limits` na hora de conferir, sem guardar cópia.**
- `service_vars.rs` (ADR 0037): as marcas `{port}`, `{port.<nome>}` e `{data}` que deixam um serviço rodar na pasta
  do projeto e na worktree de cada tarefa. **Só nos valores do ambiente e na URL de saúde, nunca no texto do
  comando**, nem no `env_file` (conteúdo do projeto); quem dá a porta e a pasta é o daemon. Serviço sem nenhuma
  marca não sobe para uma tarefa.
- `task_pull.rs` + `manager/pulls.rs` (ADR 0038): o pull request da tarefa isolada. **Publicar é pedido do
  usuário, ou do assistente para o que ele delegou (`auto_pulls` do plugin oficial, ADR 0039)**, pela capacidade `pulls` do provedor (sem `git push`), e a tarefa segue em revisão com a worktree de
  pé. **O texto que sai passa por `redaction::redact`** e sai com as menções desarmadas. Ele descreve a mudança, nunca o pedido, e o de um PR aberto só muda a pedido e se ninguém o editou no serviço. Refazer o
  branch só com `rebuild`, depois do `PublishWarn`.
- `git/delivered.rs` + `manager/delivered.rs` e `manager/build_cleanup.rs` (ADR 0121): a worktree encerrada quando o pull request é mesclado e o build das
  paradas. **Apagam pastas: o que não deu para saber deixa como está.** Quem passa a usar a pasta de uma tarefa entra em `Manager::parked` ou, no daemon, em
  `set_folder_watch`.
- `git/triage.rs` + `manager/triage.rs` (ADR 0124): o Coveiro. A triagem só lê, sem rede; **só a pessoa descarta, e a cópia conferida vem antes**. Quem está em
  uso é dito por `parked` e `engaged`, nunca por um critério novo.
- `conversation_links.rs` + `manager/conversation_links.rs` (ADR 0069): os PRs e itens ligados à conversa, achados no fim do turno
  pelas regras de link dos provedores. **Só lê do provedor**, e o que o usuário tirou fica `hidden`, para não voltar. O que conta como criação sai de `creates`.
- `assistant.rs` + `manager/assistant.rs` + `store/assistant.rs` (ADR 0039): o assistente que controla o agent-vision.
  **O poder é da conversa**, não do preset: só a tarefa com a meta `assistant.role` chama as ferramentas
  (`reach_of`), e o namespace `assistant.*` é do daemon. Só o token mestre fala com uma conversa dessas, chama o
  assistente ou muda o nível. Ferramenta nova entra em `assistant::TOOLS` com a classe decidida: ler executa,
  mudar passa pelo nível, e o que não tem volta, sai para fora ou grava um comando (`Guarded`) pede o clique em
  qualquer nível. Serviço, workflow, agendamento, bot, pergunta e preferência ficam em `manager/assistant/operations.rs` (ADR 0111), que **só confere e chama** a função
  que já atende os outros. O que um bot pede ao usuário fica em `manager/assistant/requests.rs` (ADR 0109): **nunca executa**, só o que está em `ASKABLE` e só onde o bot alcança. **Sem o clique, só o que uma rota com linha na tabela de escopos já faz, e o que uma conversa de projeto já faz**, e **todo pedido tem
  um fim só**. O que ele delega é subtarefa da conversa, e o que uma leitura traz de fora é texto de terceiros.
- `problems.rs` + `manager/problems.rs` (ADR 0110): o que não está bem e o que resolve. **A regra mora só ali**: a aba Sistema, o cabeçalho, o painel do
  assistente e o `av doctor` leem a mesma lista. Fato que o core não conhece chega por `problems::Host`; o comando de login sai do adapter
  (`login_args`). Ler não abre processo, só `check`. **Nada de útil mora só no assistente**: a peça nova sai com um cliente fora dele.
- `direct.rs` + `manager/direct.rs` (ADR 0076): a orquestração direta, a conversa raiz que propõe o plano e o coordena ela mesma. **Sem
  plano aprovado ela é só leitura e não abre subtarefa por caminho nenhum** (`awaiting_plan`), nunca recebe as ferramentas do
  assistente, e só o token mestre aprova. Caminho novo que crie subtarefa passa por `check_tree_room`.
- `service_profiles/` (ADR 0123): os perfis de linguagem, para os serviços, as suítes, a limpeza do build, as buscas e a atividade ao vivo. **O que
  depende da linguagem é um método do perfil, sem padrão**, nunca uma lista em outro módulo. Um perfil novo é
  um arquivo ao lado, listado em `PROFILES` (passo a passo em `docs/contribuir/adicionar-perfil-de-servico.md`). Mudou o que um atende? Regere a
  tabela com `UPDATE_REFERENCE_DOCS=1 cargo test -p av-core suporte_em_dia`.
  O conteúdo do projeto não é confiável: leitura limitada por `ProjectFiles` e comando sempre montado pelo perfil.
- `agent_folder.rs`: a pasta em que o agent está, se a CLI o levou para outra worktree no meio da conversa. **Só para mostrar**: `Task::run_dir()`
  não muda. Outra CLI informa pelo mesmo `EventKind::AgentFolder`.
- `features.rs` (ADR 0058): a matriz de compatibilidade, com o que cada CLI atende de cada recurso e as versões conferidas. **Recurso que
  depende da CLI entra ali**, e o app pergunta por ele (`useAgentFeature`), nunca por qual é a CLI, com a resposta das quatro, e "não levantado" quando ninguém conferiu. Mudou? Regere a página com
  `UPDATE_REFERENCE_DOCS=1 cargo test -p av-core matriz_em_dia`.
- `levels.rs` (ADR 0051): os níveis `light`, `standard` e `strong` do `delegate` e quem atende cada um. O nível vira CLI e
  modelo só na abertura da tarefa, e não se mistura com preset.
- `run_choice.rs` + `manager/run_choice.rs` (ADR 0065): com que CLI, conta, modelo e esforço a tarefa roda. **A regra mora só ali**: quem monta um
  `TaskSpec` deixa `None` no que ninguém pediu (texto vazio é o padrão da CLI), e o app pergunta por `useRunChoice`, sem repetir a ordem das
  camadas. Quem reenvia uma spec já resolvida usa `SubmitOptions::settled`. A pasta da conta sai de `account_home`, que recusa a que saiu da lista.
- `compaction.rs` + `manager/compaction.rs` (ADR 0075): até onde a conversa cresce antes de a CLI compactar. **Só duas camadas, o valor do
  agent-vision para a CLI ou o que ela já tem**: não crie um por projeto, preset ou conversa. O que o daemon ajusta no processo além do
  pedido da tarefa (isto e o prazo do cache) vai por `adapters::Tuning`, lido uma vez por turno.
- `machines.rs` + `manager/machines.rs` (ADR 0129): a identidade do daemon entre computadores (reinício, backup restaurado, pasta copiada) e o que o banco guarda da
  ligação. **Sem rede e sem segredo**: só hashes e onde o segredo ficou.
- `manager/workflows/remote.rs` (ADR 0130): os passos de workflow em outra máquina. A linha do passo guarda a fase, e cada efeito é gravado com ela na mesma transação, com ids
  tirados do `client_ref`. **Quem muda a cópia de uma tarefa remota chama `Manager::remote_changed`**, sem trava na mão. O que a pessoa pede depois de o passo acabar é de
  `later.rs`. Testes em `tests/workflows_remote.rs`, com a
  máquina de mentira de `tests/fake_machine/`.
- `store/remote_tasks.rs` + `manager/remote_tasks.rs` (ADR 0126): a fila e a cópia das tarefas pedidas a outras máquinas, **fora de `tasks`**. Tudo o que vem de uma
  máquina passa por `fence`: a mesma entrada e a mesma geração.
- `remote.rs` + `manager/remote_inbox.rs` + `store/remote_inbox.rs` (ADR 0126): o contrato das tarefas em outra máquina e o lado que as executa. **Cada pedido do
  central é conferido de novo, e a liberação vale na transação que abre o turno** (`Store::start_turn`). O que repete um pedido não o faz duas vezes: a
  referência é gravada junto com o efeito.
- `awake.rs` + `manager/awake.rs`: o computador não dorme com um agent trabalhando. **Um pedido só ao sistema, ligado apenas pelo `serve`**, atrás
  da porta `SleepPort` (falsa nos testes), e quem trabalha sai do barramento, não do banco. O inibidor abre fora do `process::spawn` de propósito.
- `limits.rs` (ADR 0048): o limite opcional de CPU e memória, um cgroup só para a soma do que o daemon abre (Linux com
  systemd). O processo entra por `limits::confine`, que `process::spawn`, `Tree::adopt` e o terminal já chamam. Falha aberta. Os comandos do
  systemd saem de `systemd.rs`, que o `av_daemon::launch` também usa.
- `sessions.rs`, `session_stats.rs`: sessões locais das CLIs, **só dentro dos projetos cadastrados e somente
  leitura: nunca escreva nessas pastas.** As exceções são o statusline (`statusline.rs`) e ligar as CLIs ao
  agent-vision (`cli_link.rs`), e só a pedido do usuário. `session_folders` olha fora dos projetos só atrás do caminho e da
  data, para o assistente de configuração sugerir pastas (rota só do token mestre).
- `turn_context.rs` + `store/usage/context.rs`: o contexto por turno (início, pico, fim e composição) no histórico de uso. **Não é o uso, que soma as
  chamadas**, e a regra do crescimento e da quebra mora só em `ContextTurn::after`. O que a CLI não informou fica nulo.
- `sessions/subagents.rs` + `manager/cli_subagents.rs` (ADR 0070): os subagentes que a CLI abriu numa tarefa, lidos do histórico a
  partir da sessão dela. **É só para mostrar: não passa pelo índice nem pelo uso**, e um subagente só abre pelo id que saiu da lista.
- `connections.rs` (ADR 0013): conexões, os servidores MCP do usuário. **A credencial é só referência**
  (variável do daemon ou comando), nunca o valor. A tarefa guarda a lista de nomes resolvida no envio
  (`resolve`); a definição vem do cadastro na hora da chamada. O que vem de bundle entra desligado.
- `skills.rs`: biblioteca de skills em `<dados>/skills`. Leitura confinada à pasta da skill, sem seguir link;
  importar é copiar, sem links. Onde cada skill vale fica em `settings` (`skills`).
- `cli_config.rs`: lê, **sem gravar**, os servidores MCP configurados nas CLIs para importar. Segredo escrito
  no arquivo nunca é copiado.
- `cli_link.rs`: registra `av mcp` como servidor `agent-vision` nas CLIs, só a pedido do usuário: pelo
  `mcp add` da própria CLI (também o `agy`), e no Oh My Pi pelo `mcp.json` com backup.
- `cli_skill.rs`: as skills embutidas, `agent_vision_skill.md` (usar o MCP e a `av`) e `agent_vision_plugin_skill.md` (escrever um
  plugin, que vale também dentro de uma tarefa). Só mexe na cópia com o carimbo dela; mudou uma ferramenta ou um comando que elas
  citam? Atualize o texto.
- `jobs.rs` + `manager/jobs.rs` (ADR 0017): operações longas pedidas pelo usuário rodam como job
  (`Manager::start_job`), com a rota respondendo `202`. Operação nova desse tipo vira job em vez de inventar
  trava própria; confira o pedido antes de abrir o job e chame `check_cancelled` nos pontos seguros.
- `comms/`: quem criou quem e quem falou com quem. Mudou o que um extrator grava? Suba `comms::INDEX_VERSION`.
- `git.rs`: git com `git2` (libgit2 vendorizada). **Não troque por chamadas ao binário `git`**: o
  `git status` executa comandos da config do repositório e os agents editam essas pastas.
- `git_remote.rs` + `manager/project_clone.rs` (ADR 0047): clonar um projeto e buscar do remoto. **É o único lugar que
  chama o binário `git`, e só no espelho** (`<dados>/git`) e na pasta nova que sai dele; a pasta do projeto cadastrado
  só a libgit2 atualiza (`git::pull_from_mirror`), sem perder trabalho local. Credencial nunca passa pelo daemon, e o
  endereço só entra por `Source::parse`.
- `nofollow.rs`: pastas abertas sem seguir links, no Unix (`openat`) e no Windows (handles presos). Toda
  leitura de conteúdo de projeto que um agent mexe (perfis de serviço, editor do daemon) passa por ele.
- `paths.rs`: pasta do usuário e caminhos do sistema numa regra só. **Não leia `HOME` direto**: use
  `paths::home()` (`USERPROFILE` no Windows); `~` por `expand_home`/`strip_tilde`; caminho guardado ou
  comparado por `paths::canonicalize` (sem `\\?\` no Windows); "está dentro da pasta" por `is_within`/`same`,
  nunca `starts_with('/')` ou `trim_end_matches('/')` em caminho do sistema. O app repete a regra em `lib/paths.ts`.
- `shell.rs`: o shell do daemon (`AV_SHELL`; sem ela, `$SHELL` no Unix e `pwsh`, `powershell` ou `cmd` no
  Windows) e a sintaxe dele. Terminais soltos, serviços, perfis de serviço e o "Configurar com IA" montam o
  comando por `Shell`/`Syntax`; **dado do usuário nunca entra entre aspas montadas à mão** (base64 no
  PowerShell, linha crua no cmd).
- `providers/` (ADR 0071): a porta `ProviderHost`, que o daemon atende com os plugins, e as regras de endereço de
  cada provedor (`rules.rs`). **Resposta de provedor é conteúdo de fora**, mesmo a de um oficial.
- `integrations.rs`: os work items por cima dessa porta. Imagem só sai se estiver no texto do item (de
  fora, por `remote_image.rs` do daemon: **nunca afrouxe a checagem de endereço público**, a URL é de quem escreveu
  o item). O provedor de um item é `ProviderId` (texto), e o que o plugin devolve passa por `untrusted`.
- `manager/local_images.rs` (ADR 0029): a imagem que a CLI só cita pelo caminho (Antigravity), copiada na hora do
  evento. **O caminho é texto do agent**: só as pastas da tarefa e da conversa dela, por `nofollow`.
- `update.rs` (ADR 0062) + `update.rs` do daemon, da CLI (`av update`) e do `app/src-tauri`: a versão nova. **O manifesto não é confiável: quem decide
  é a assinatura**, que cobre o arquivo, o nome e a versão. Nada é instalado sem pedido, e a chave privada só existe no job final do release.
- `images.rs`: o tipo de uma imagem pelos bytes, para todo chamador. **SVG só com `Svg::Accept`, e só para o que
  nasce na máquina** (ferramentas, anexos, arquivos da tarefa, sessões locais) e para os pacotes da loja, que são assinados; imagem de
  fora, anexo de work item e avatar usam `Svg::Refuse`.
- `packages/` (ADR 0099) + `packages/` do daemon: a loja. O core confere o catálogo assinado e o que cada item diz; busca, disco e rotas são
  do daemon. **Só vale o que a assinatura cobre**, o tipo do item decide o que ele pode fazer, e a pasta instalada é o registro (sem tabela).
  `packages/showcase.rs` (ADR 0102): a vitrine, que só informa. Um problema nela nunca tira o pacote, e nenhuma decisão sai dela.
  `packages/library.rs` + `manager/packages.rs` (ADR 0101): servidor MCP, skill, preset e workflow. **Nada age ao chegar, e o que a pessoa mudou só troca se ela
  pedir.** Campo novo que ela possa escolher segue a loja só enquanto estiver como a loja o deixou (`follow`).
- `orchestration_profiles.rs` (ADR 0046): perfis e etapas da orquestração (`per_task` e `on_finish`).
- `panels.rs` + `manager/panels.rs` (ADR 0066): os painéis que o agent monta na resposta. O catálogo é o do app
  (`app/src/components/json-render/catalog.ts`): mudou? Rode, em `app/`, `UPDATE_PANEL_CATALOG=1 pnpm vitest run src/json-render-catalog.test.ts`
  e atualize `docs/referencia/paineis.md`. O texto que ensina o agent é o `panels/guide.md`, repetido na página (um teste compara).
- `handoff.rs` (ADR 0049): continuar a conversa em outra CLI. O que passa de uma para a outra vai nas instruções
  da tarefa nova, **como dado entre `<data>` e com teto de tamanho**.
- `benchmarks.rs` (+ `benchmarks.rs` do daemon): benchmarks e preços do Artificial Analysis, com a chave do próprio usuário e só a pedido dele. **Nunca embuta um snapshot desses dados no código ou no repositório**, e a chave nunca vai para log, banco, argv ou resposta.
- Outros: `catalog.rs` (modelos e preços), `cost.rs` (regra única de custo), `process.rs` (`CappedLines`, `spawn`/`spawn_agent` e `Tree`), `bundle.rs`, `export.rs`.

## Armazenamento (SQLite)

As tabelas estão descritas em `docs/conceitos/armazenamento.md`. O esquema e as conexões ficam em `store.rs`, e as consultas, por assunto, em `store/`. Regras:

- **Fonte da verdade:** SQLite via `rusqlite` (WAL). Uma conexão grava (`conn()`) e várias só leem (`read()`): **use `read()` em todo método que só lê.** As rotas chamam o `Manager` por `blocking` (`spawn_blocking`).
- Toda gravação de tarefa passa por `upsert_task`, que grava o feed `task_changes` na mesma transação; nada grava `tasks` por fora.
- `store/history.rs` + `manager/history_retention.rs` (ADR 0120): a retenção do detalhe das ferramentas. Um evento gravado só muda com `UPDATE`,
  que não refaz o índice da busca. **Na gravação, o arquivo que o agent escreve fica inteiro**: só a retenção o corta.
- Índices sobre expressões JSON: a consulta precisa usar a expressão idêntica à do índice para ele valer.
- Mudanças de esquema usam `CREATE TABLE IF NOT EXISTS` no `open`. **Bancos existentes precisam continuar abrindo.**

## Testes do core

- `tests/manager.rs`: integração com CLI falsa via `Manager::with_binaries` e `Store::in_memory()`. Esse
  construtor e `Limits::default()` deixam a sessão viva desligada; a dela fica em `tests/live.rs` (Claude Code) e
  `tests/live_agents.rs` (Codex e Oh My Pi), com CLIs falsas que falam o protocolo de cada uma nos dois sentidos.
- A CLI falsa é um script sh gravado por `av_fake_cli::sh` (`crates/fake-cli`, só de teste): no
  Unix com `#!/bin/sh`, no Windows com um lançador `.exe` que o roda pelo `sh` do Git. Abra pelo
  `av_fake_cli::program` e use `av_fake_cli::sh_path` para pôr caminhos dentro do script.
