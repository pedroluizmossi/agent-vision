# AGENTS.md

agent-vision é um orquestrador local de agents de IA. Ele delega tarefas para as CLIs **Claude
Code** (`claude`), **Codex** (`codex`), **Oh My Pi** (`omp`) e **Antigravity** (`agy`), guarda tudo em SQLite e mostra o
andamento ao vivo pela CLI `av`, pela API HTTP/WebSocket e pelo app desktop (Tauri + React).

A documentação de uso, da API e das variáveis de ambiente está em `docs/` (índice em `docs/README.md`);
os conceitos (arquitetura, ciclo da tarefa, worktrees, armazenamento, segurança) ficam em `docs/conceitos/`
e as decisões de arquitetura em `docs/contribuir/decisoes/`. Este arquivo traz o mapa do código, as regras
que não podem ser quebradas e as convenções. **Cada módulo do Rust explica as próprias regras no `//!` do
topo: leia antes de mexer.**

## Documentação

**Antes de criar, editar, mover, remover ou revisar documentação, leia o
[Guia de documentação](docs/contribuir/documentacao.md).** Isso também vale para mudanças de código
que exigem atualizar a documentação, conteúdo MDX e componentes da central em `app/src/docs/`.
O Markdown em `docs/` é a fonte compartilhada pelo repositório e pelo app. O cabeçalho YAML alimenta
o menu, a busca, a paleta e a ajuda contextual. Roteiros MDX ficam em `docs/interativos/` e componentes
reutilizáveis em `app/src/docs/`. Não duplique o catálogo em React. Em `app/`, confira o conteúdo com
`pnpm vitest run src/documentation.test.ts`.

## Mapa do repositório

```
crates/core    (av-core)    domínio, adapters das CLIs, Manager e SQLite
crates/daemon  (av-daemon)  axum: REST + WebSocket em 127.0.0.1:7317, terminais PTY, MCP, plugins
crates/cli     (av)         CLI; `av daemon` sobe o daemon
crates/plugin-sdk (av-plugin-sdk) SDKs dos plugins (Rust, `ts/`, `python/`; um arquivo cada, que o `av plugin new` copia)
crates/official-plugins (av-official-plugins) GitHub, Azure DevOps, ai-memory e Code Index, compilados com o daemon e falando o mesmo protocolo
crates/fake-cli (av-fake-cli) CLI falsa dos testes (só de teste)
app/                        React + Vite (UI)
app/src-tauri               shell Tauri; sobe um daemon embutido
site/                       site do GitHub Pages; o build lê `docs/` e as artes do app, sem copiar para o git
```

- **O daemon é o dono dos processos.** Tarefas e terminais rodam nele. Fechar a CLI ou a UI não
  encerra os agents (exceto o daemon embutido do app, que termina junto com ele).
- `cargo build` na raiz ignora o crate Tauri (`default-members`), que no Linux usa GTK4 + CEF (Tauri 3).
  Use `cargo build -p agent-vision-app` ou `pnpm tauri build`.
- **Plugins oficiais** (`plugins/`): o build do daemon confere o SHA-256 de cada arquivo em `plugins/catalog.json`,
  e cada plugin leva uma cópia do SDK. Mudou um arquivo de plugin oficial ou um SDK de `crates/plugin-sdk`? Rode
  `python3 scripts/plugin-catalog.py`, que iguala as cópias e regera o catálogo, e commite o resultado. O resumo do pacote já lançado vai para `previous`: é por ele que o daemon sabe que pode trocar
  o pacote instalado sem apagar mudança do usuário.
- **Provedores** (ADR 0071): o core conhece **capacidades** (`work_items`, `pulls`, `repo_status`, `links`, `git_auth`,
  `account`, `code_insights`), nunca um site pelo nome. GitHub, Azure DevOps, ai-memory e Code Index são plugins de
  `crates/official-plugins`, que **não depende do core nem do daemon**. Tela, rota ou regra nova que valha para um provedor sai da capacidade ou do que o
  manifesto declara em `[provides]`, sem `if` por id. Mudou o `[provides]` de um deles? Regere o que os testes do app
  leem com `UPDATE_PROVIDERS=1 cargo test -p av-daemon provedores_do_app_em_dia`.
- **Plataformas** (ADR 0027): daemon, CLI e app nativos no Linux e no Windows; não há suporte a macOS. O que
  difere entre os dois fica atrás de três módulos do core: **processo só por `av_core::process`**
  (`spawn`/`spawn_agent`, ou `Tree::adopt` para o PTY: um `Command::spawn` direto fica fora do Job Object no
  Windows; o raro processo que não é da árvore, como o editor, leva `process::no_window`), **pasta do usuário
  e caminho só por `av_core::paths`** e
  **shell só por `av_core::shell`**. Código só de um sistema leva `#[cfg(unix)]`/`#[cfg(windows)]`, e o que
  falta no Windows fica marcado `PENDENTE` no código e listado em `docs/comecar/windows.md`. No Windows, o plugin só roda
  com aprovação explícita do conteúdo atual, sem sandbox. No Linux, mantenha o bubblewrap obrigatório.

### `crates/core`

- `model.rs`: tipos do domínio (`TaskSpec`, `Task`, `EventKind`, `BusMessage`, `Project`, `Preset`...),
  serializados em `snake_case`.
- **Tipos do TypeScript gerados (ts-rs):** os tipos que a API devolve levam `#[derive(ts_rs::TS)]` e
  `#[ts(export, export_to = "core.ts")]`. Mudou um desses tipos? Rode `cargo bindings`, que regera
  `app/src/bindings/core.ts` inteiro, e commite o arquivo. O `cargo test` nunca grava ali: o teste
  `core_ts_em_dia` (`core_ts.rs`) só compara e falha, também no CI, se o arquivo estiver desatualizado.
  Um tipo novo que vai para o app ganha os dois atributos, e os tipos que ele usa também; não há lista a manter.
  `skip_serializing_if` só vira `?:` com `default` junto (sem `default`, use `#[ts(optional)]`);
  `serde_json::Value` leva `#[ts(type = "unknown")]`; nome diferente no TS usa `#[ts(rename = "...")]`.
  Só o core gera: os tipos do daemon e os de query string (`TaskFilter`, `SystemInfo`, `TerminalInfo`...)
  seguem à mão no `app/src/api.ts`.
- `adapters/`: um arquivo por CLI (o Claude Code é a pasta `adapters/claude/`, com o protocolo da sessão viva em
  `session.rs`), atrás do trait `Adapter` (regras no `//!` de `mod.rs`): o que é particular de um
  provider fica nele, e `Runner`, banco e app não perguntam qual é. Medida acumulada na sessão sai marcada em
  `Result.cumulative` e o `Runner` desconta pela `Task.meter`. Por CLI, `build_invocation` (argv e stdin a partir do `Turn`) e `parse_line` (JSONL da
  CLI em `EventKind`), com testes de linhas JSONL reais no fim do arquivo.
- `manager/`: o `Manager`, um `impl Manager` por assunto; as regras das tarefas estão no `//!` de
  `manager/mod.rs`. Invariantes:
  - **A tarefa copia o preset e as instruções do projeto no envio** (`prepare_spec`): editar um preset
    nunca muda tarefas existentes.
  - Campos do usuário (`pinned`, `notes`, `labels`, `meta`, `chat`, `title`, `queue`, `source`, `related`, `links`, `commented_at`, `closed_at`, `dismissed_plan`) são gravados só por `Store::update_task`;
    quem grava o andamento (`Runner`, worktrees) usa `Store::save_task_state`. Campo novo desse tipo entra em
    `UserFields` (`store.rs`), e tarefa que já existe nunca é gravada com `Store::save_task`.
  - `Task.status` é o estado do trabalho (ADR 0021): escolha entre `is_idle` (nenhum turno em andamento) e `is_settled`
    (trabalho acabou), e use `succeeded` em vez de comparar com `Completed`.
  - Todo fim de turno passa por `Manager::close_turn`, e toda invocação de subtarefa por `Store::start_turn`
    (ADR 0022): fora deles a entrega ao pai se perde. A ordem das travas está no `//!` de `manager/mod.rs`.
  - O `Runner` é uma task assíncrona: banco ali só por `store::off_runtime`.
  - Quem confere o estado de uma tarefa e depois age (`send_message`, `delegate`) segura `Inner.claims`
    entre as duas coisas.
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
- **Autonomia** (ADR 0050): dois níveis, `read_only` e `full` (o padrão em tudo, inclusive revisões e bots). `edit` e
  `ask` só existem como nomes antigos aceitos na leitura. Não crie nível novo nem limite por tela.
- **Antigravity na sessão viva** (ADR 0057): a ponte `av agy-hub` (`crates/cli/src/agy_hub/`) sobe o `agy --hub` e traduz o que
  ele conta. **O hub ignora o `--settings`: as regras do só leitura vão em toda mensagem**, e o token dele nunca sai no
  argv, no log nem numa linha para o daemon.
- `manager/hub.rs` (ADR 0020): delegação pelas sessões do terminal (`av mcp`). Teto por projeto em
  `settings` (sem escolha, `full`), mudado só com o token mestre. **Toda CLI aberta para um agent leva `adapters::TASK_ENV`** e abre por `process::spawn_agent` (no Windows,
  o job das tarefas, que o `av mcp` consulta), senão
  a tarefa alcança estas ferramentas pelo MCP do usuário.
- `work.rs` + `manager/work.rs`: o planejamento. O que o item aceita (`blocked`), o prompt de execução e o nível
  em que um tipo da fonte é trazido saem daqui; o app só mostra, não repita a regra lá.
- `workflows/` + `manager/workflows.rs` + `store/workflows.rs`: o motor de workflows (YAML em `<dados>/workflows`, gravado só
  pela pessoa em `manager/workflows/library.rs`; cada passo
  `agent` é uma tarefa comum). **Nenhuma integração tem nome ali**: o que é de fora é a ferramenta de um plugin (passo
  `tool`), pela porta `WorkflowSteps`, que o daemon atende em `workflow_steps.rs`. A execução guarda uma cópia do YAML, e só
  a pessoa responde uma confirmação. **O trabalho isolado segue as dependências** (`workflows/place.rs`, regra pura, e
  `manager/workflows/folders.rs`): o passo nunca cai na pasta do projeto no lugar da worktree que chegaria a ele.
- `manager/bots.rs` (ADR 0034): bots genéricos. **A execução de um bot é uma tarefa comum** (`bot_run`, com `meta`
  `bot.*`); com a autonomia do preset. **Nenhum evento dispara pelo passado**
  (a primeira volta só registra), execução de bot nunca dispara `task_failed`, e há teto por hora por bot
  (`AV_BOT_RUNS_PER_HOUR`). Vínculo em uso não se apaga (`link_in_use`). Meta `bot.*`/`schedule.*` e `client_ref`
  `bot:`/`schedule:` são só do daemon.
- `schedules.rs` + `manager/schedules.rs` + `store/schedules.rs` (ADR 0034): agendamentos do app (bot ou tarefa).
  O cálculo das datas é puro, na hora local recebida por parâmetro (teste o horário de verão); o disparo leva
  `client_ref` da hora marcada, para a queda do daemon não abrir duas tarefas.
- `manager/avatars.rs`: avatares de presets e bots. Imagem enviada só PNG, JPEG ou WebP, conferida pelos bytes,
  em `<dados>/avatars`; arte e ícone são do app (`app/src/assets/avatars`, `lib/avatars.ts`).
- `orchestration.rs`: a tabela `TOOLS` é a fonte única do JSON Schema do MCP e da extensão do Oh My Pi.
  O Antigravity, que só aceita MCP por arquivo, recebe o servidor pela pasta `<dados>/agy-mcp` (`--add-dir`), com a
  ponte stdio `av mcp task` (`crates/cli/src/mcp.rs`), que herda endereço e token do ambiente: nada de segredo no arquivo.
  Uma tarefa só alcança as próprias subtarefas; autonomia nunca maior que a do pai (`Manager::delegate`).
- `questions.rs` + `manager/questions.rs` (ADR 0053): as perguntas que o agent deixa para o usuário (`question_*`), guardadas na
  tarefa como a fila. **Nenhuma ferramenta responde**: só a rota do token mestre, e a resposta é uma mensagem comum.
- `manager/subtask_limits.rs` (ADR 0060): os três limites de subtarefas que mudam pelo app sem reiniciar (ambiente, depois
  banco, depois padrão). **Leia o limite por `Manager::limits` na hora de conferir, sem guardar cópia.**
- `service_vars.rs` (ADR 0037): as marcas `{port}`, `{port.<nome>}` e `{data}` que deixam um serviço rodar na pasta
  do projeto e na worktree de cada tarefa. **Só nos valores do ambiente e na URL de saúde, nunca no texto do
  comando**, nem no `env_file` (conteúdo do projeto); quem dá a porta e a pasta é o daemon. Serviço sem nenhuma
  marca não sobe para uma tarefa.
- `task_pull.rs` + `manager/pulls.rs` (ADR 0038): o pull request da tarefa isolada. **Publicar é pedido do
  usuário, ou do assistente para o que ele delegou (`auto_pulls` do plugin oficial, ADR 0039)**, pela capacidade `pulls` do provedor (sem `git push`), e a tarefa segue em revisão com a worktree de
  pé. **O texto que sai passa por `redaction::redact`** e sai com as menções desarmadas. Ele descreve a mudança, nunca o pedido, e o de um PR aberto só muda a pedido e se ninguém o editou no serviço. Refazer o
  branch só com `rebuild`, depois do `PublishWarn`.
- `conversation_links.rs` + `manager/conversation_links.rs` (ADR 0069): os PRs e itens ligados à conversa, achados no fim do turno
  pelas regras de link dos provedores. **Só lê do provedor**, e o que o usuário tirou fica `hidden`, para não voltar. O que conta como criação sai de `creates`.
- `assistant.rs` + `manager/assistant.rs` + `store/assistant.rs` (ADR 0039): o assistente que controla o agent-vision.
  **O poder é da conversa**, não do preset: só a tarefa com a meta `assistant.role` chama as ferramentas
  (`reach_of`), e o namespace `assistant.*` é do daemon. Só o token mestre fala com uma conversa dessas, chama o
  assistente ou muda o nível. Ferramenta nova entra em `assistant::TOOLS` com a classe decidida: ler executa,
  mudar passa pelo nível, e o que não tem volta, sai para fora ou grava um comando (`Guarded`) pede o clique em
  qualquer nível. **Sem o clique, só o que uma rota com linha na tabela de escopos já faz**, e **todo pedido tem
  um fim só**. O que ele delega é subtarefa da conversa, e o que uma leitura traz de fora é texto de terceiros.
- `direct.rs` + `manager/direct.rs` (ADR 0076): a orquestração direta, a conversa raiz que propõe o plano e o coordena ela mesma. **Sem
  plano aprovado ela é só leitura e não abre subtarefa por caminho nenhum** (`awaiting_plan`), nunca recebe as ferramentas do
  assistente, e só o token mestre aprova. Caminho novo que crie subtarefa passa por `check_tree_room`.
- `service_profiles/`: perfis de linguagem dos serviços. O núcleo não sabe de linguagem: um perfil novo é
  um arquivo ao lado, listado em `PROFILES` (passo a passo em `docs/contribuir/adicionar-perfil-de-servico.md`).
  O conteúdo do projeto não é confiável: leitura limitada por `ProjectFiles` e comando sempre montado pelo perfil.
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
- `limits.rs` (ADR 0048): o limite opcional de CPU e memória, um cgroup só para a soma do que o daemon abre (Linux com
  systemd). O processo entra por `limits::confine`, que `process::spawn`, `Tree::adopt` e o terminal já chamam. Falha aberta.
- `sessions.rs`, `session_stats.rs`: sessões locais das CLIs, **só dentro dos projetos cadastrados e somente
  leitura: nunca escreva nessas pastas.** As exceções são o statusline (`statusline.rs`) e ligar as CLIs ao
  agent-vision (`cli_link.rs`), e só a pedido do usuário. `session_folders` olha fora dos projetos só atrás do caminho e da
  data, para o assistente de configuração sugerir pastas (rota só do token mestre).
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
- `cli_skill.rs` + `agent_vision_skill.md`: a skill embutida que ensina as CLIs a usar o MCP e a `av`. Só mexe na
  cópia com o carimbo dela; mudou uma ferramenta ou um comando que ela cita? Atualize o texto.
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
  nunca `starts_with('/')` ou `trim_end_matches('/')` em caminho do sistema. O app repete a regra em
  `lib/paths.ts`.
- `shell.rs`: o shell do daemon (`AV_SHELL`; sem ela, `$SHELL` no Unix e `pwsh`, `powershell` ou `cmd` no
  Windows) e a sintaxe dele. Terminais soltos, serviços, perfis de serviço e o "Configurar com IA" montam o
  comando por `Shell`/`Syntax`; **dado do usuário nunca entra entre aspas montadas à mão** (base64 no
  PowerShell, linha crua no cmd).
- `legacy_tools.rs` (ADR 0074): os campos `code_index` e `ai_memory` de dados antigos, só na leitura, viram `plugin_tools`.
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
  nasce na máquina** (ferramentas, anexos, arquivos da tarefa, sessões locais); imagem de fora, anexo de work item e
  avatar usam `Svg::Refuse`. O app mostra SVG só em `<img>` com URL `blob:` e nunca o abre numa aba
  (`canOpenInTab`), e o daemon serve imagem e anexo com `nosniff` e `FILE_CSP` (`routes/mod.rs`).
- `continuous.rs` + `manager/work/continuous.rs` (ADR 0045): o trabalho contínuo por projeto. A regra que decide
  se o daemon inicia uma tarefa planejada sozinho é pura e fica no core. **Só o que a política autorizou, e nada
  retroativo**: o que já existia quando ela foi ligada nunca dispara, e uma versão da demanda que já abriu
  execução não abre outra. Em `simulate`, nada inicia.
- `orchestration_profiles.rs` (ADR 0046): perfis e etapas da orquestração (`per_task` e `on_finish`).
- `panels.rs` + `manager/panels.rs` (ADR 0066): os painéis que o agent monta na resposta. O catálogo é o do app
  (`app/src/components/json-render/catalog.ts`): mudou? Rode, em `app/`, `UPDATE_PANEL_CATALOG=1 pnpm vitest run src/json-render-catalog.test.ts`
  e atualize `docs/referencia/paineis.md`. O que o app conserta sozinho não é erro ali. O texto que ensina o agent é o `panels/guide.md`, repetido na página
  (um teste compara). **Nenhuma mensagem sai de um painel sem clique**, e HTML e script do agent só rodam no `Preview`, na página
  isolada de `routes/panels.rs` do daemon: não afrouxe a CSP dela.
- `handoff.rs` (ADR 0049): continuar a conversa em outra CLI. O que passa de uma para a outra vai nas instruções
  da tarefa nova, **como dado entre `<data>` e com teto de tamanho**.
- `benchmarks.rs` (+ `benchmarks.rs` do daemon, que faz as chamadas): benchmarks e preços do Artificial Analysis,
  com a chave do próprio usuário e só a pedido dele. **Nunca embuta um snapshot desses dados no código ou no
  repositório**, e a chave nunca vai para log, banco, argv ou resposta.
- Outros: `catalog.rs` (modelos e preços), `cost.rs` (regra única de custo), `process.rs` (`CappedLines`;
  `spawn`/`spawn_agent` e `Tree`: todo processo que o daemon abre, encerrado com a árvore, pelo grupo no Unix e
  por Job Object no Windows), `template_vars.rs` (o app repete em `lib/template-vars.ts`), `bundle.rs`, `export.rs`,
  `store.rs` (ver **Armazenamento**).
- `tests/manager.rs`: integração com uma CLI falsa via `Manager::with_binaries` e `Store::in_memory()`. Esse
  construtor e `Limits::default()` deixam a sessão viva desligada; a dela fica em `tests/live.rs` (Claude Code) e
  `tests/live_agents.rs` (Codex e Oh My Pi), com CLIs falsas que falam o protocolo de cada uma nos dois sentidos.
  A CLI falsa é um script sh gravado por `av_fake_cli::sh` (crate `crates/fake-cli`, só de teste): no
  Unix com `#!/bin/sh`, no Windows com um lançador `.exe` que o roda pelo `sh` do Git. Abra pelo
  `av_fake_cli::program` e use `av_fake_cli::sh_path` para pôr caminhos dentro do script.

### `crates/daemon`

- `lib.rs`: `router()` junta as rotas e aplica as camadas; `Config::from_env()`; a segurança (`guard`): só
  `127.0.0.1`, `Host` local (contra DNS rebinding), `Origin` numa lista permitida e o token mestre em toda
  rota menos `GET /api/health` e a página fixa `GET /api/preview-frame` (`Authorization: Bearer`, ou o subprotocolo `av.token.<token>` no WebSocket;
  os handlers de WebSocket respondem `.protocols(["av.v1"])`). **Não afrouxe essas checagens: o daemon
  executa processos com acesso ao disco.** Detalhes em `docs/conceitos/seguranca.md`. Nos testes,
  `Config::for_tests()` (com `TEST_TOKEN`) e o helper `call`, que manda o token.
- `routes/`: handlers por assunto, cada um com `pub(crate) fn routes()`; helpers comuns em `routes/mod.rs`
  (`blocking`, `respond`, `error`, `manager_error`). Rota nova vai no arquivo do assunto.
  **Rota nova precisa de uma decisão na tabela de escopos** (`scopes.rs`, `ROUTES`): com a linha, tokens com
  escopo e plugins a alcançam; sem ela, só o token mestre. O que abre shell, lê ou grava arquivos ou mexe em
  configuração do daemon fica sem linha.
- `routes/ws.rs`: o barramento. Erros do `Manager` saem com `code` (`ManagerError::code`), que o app traduz
  em `api.ts`.
- `mcp.rs` + `tool_sources.rs`: servidor MCP por tarefa em `/mcp/{id}`, aceito só com o token daquela
  tarefa. **O token da tarefa chega à CLI só por variável de ambiente (`AV_MCP_TOKEN`), nunca no argv.**
  Fonte nova de ferramentas é mais uma implementação de `ToolSource`, posta em `mcp::sources`; o que vem de
  fora é tratado como não confiável pelo `Toolbox`, que guarda o motivo de tudo o que fica de fora
  (`GET /api/tasks/{id}/tools`). O MCP das sessões do terminal (`/api/hub/mcp`, que o `av mcp` repassa) usa
  as mesmas fontes, só com o token mestre.
- `connections.rs` + `credentials.rs` + `stdio_mcp.rs` (ADR 0013): conexões no MCP do daemon. **Comando de
  credencial e servidor stdio rodam como o usuário, sem sandbox, e só o token mestre os cadastra**; o valor
  da credencial fica só em memória, nunca em log, banco, argv ou CLI do agent. Tarefa só leitura recebe só
  as ferramentas de leitura de cada conexão. Um processo stdio por conexão, compartilhado e encerrado ocioso.
- `routes/connections.rs`: conexões, skills, ligar as CLIs e o MCP do terminal; tudo só do token mestre,
  menos `GET /api/tasks/{id}/tools`.
- `plugins/` + `sandbox/`: plugins (ADR 0011, protocolo em `docs/referencia/plugins.md`). **Nenhum caminho
  abre processo de plugin sem `sandbox::command`**, e o encerramento é por `sandbox::stop`. O manifesto é
  conteúdo não confiável. A `meta` `<id>.by = "plugin"` só o daemon grava. Rotas `/api/plugins*` só com o
  token mestre. **Só os oficiais compilados (`embedded.rs`) rodam sem sandbox e já ligados**: o id deles é reservado e
  nada em disco vira um. `http.rs` faz a requisição do plugin e põe a credencial, **só para o domínio liberado, sem
  seguir redirecionamento com o login**: o token nunca vai para o plugin, o log ou a resposta.
- `editor.rs`: só abre pastas de tarefas e projetos que o daemon conhece, nunca um caminho vindo do cliente.
- `terminal.rs`: shell solto só em pastas que `known_dir` aceita (projetos e worktrees). O "Executar no terminal" (`terminal/run.rs`,
  ADR 0068) escreve num shell livre: **conferir e escrever é uma operação só (`Pty::type_if`), e na dúvida ele não está livre**
  (`shell_line.rs`). Só o clique o pede, e o comando nunca vai para log ou resposta.
- `service.rs`: execução dos serviços; a URL de saúde só aceita host local. O mesmo serviço roda também na worktree
  de uma tarefa isolada (ADR 0037): cada execução tem a própria chave (`run_id`), e a da tarefa acaba com a worktree.
- `task_pulls.rs` (ADR 0038): a vigia dos pull requests das tarefas (`AV_TASK_PR_WATCH_SECS`); só consulta.
- `service_tools.rs` (ADR 0032): os serviços como ferramentas MCP das tarefas e do terminal (a tarefa isolada opera a execução da worktree dela, ADR 0037). **O agent só opera os
  serviços que o usuário cadastrou**: nada ali cria ou edita um (o `service_propose` só confere e devolve um rascunho,
  que o usuário salva pelo diálogo), e o log passa pelo filtro de segredos.
- `assistant_tools.rs` + `routes/assistant.rs` (ADR 0039): as ferramentas do assistente como fonte MCP da conversa
  dele e as rotas de nível e de resposta aos pedidos, **todas só do token mestre**.
- `direct_tools.rs`: as ferramentas da orquestração direta (ADR 0076) como fonte MCP, só enquanto ela não tem plano aprovado.
- `plugins/local.rs` + `plugins/cli.rs` (ADR 0074): os pedidos `server/*` e `cli/run`, **só dos oficiais**: o servidor do próprio usuário
  e a CLI dele (ai-memory e Code Index). O plugin recebe o endereço, nunca o token, e a pasta é a que o daemon pôs no contexto. O que
  sabe de cada serviço fica no plugin: **nada de `if` por id no daemon, no core ou no app**.
- `routes/code.rs` (+ `av_core::providers::code`, que confere a resposta): a visão do código de um projeto (capacidade `code_insights`) e
  o assistente de ajuda.
- `work_watch.rs` (+ `av_core::work_watch`, que compara): a vigia dos work items. Relê cada board de toda
  fonte de tempos em tempos (`AV_WORK_WATCH_SECS`) e avisa pelo barramento; **tudo só em memória**.
- `bots.rs` e `routes/bots.rs` (ADR 0034) recebem os gatilhos e expõem o cadastro de bots e vínculos.
  A vigia de PRs usa `AV_BOT_PR_WATCH_SECS`. As rotas dos bots exigem o token mestre.
- `scheduler.rs` + `routes/schedules.rs` (ADR 0034): o relógio dos agendamentos (a cada 15 s, `AV_SCHEDULES`);
  as regras ficam no core. `routes/avatars.rs`: envio e leitura de avatares, só do token mestre.
- `service_assist.rs` (+ `av_core::service_assist`, pedido e conferência): o "Configurar com IA" do diálogo de
  serviço, um job que pergunta a uma CLI só leitura e devolve um rascunho; **nada é salvo nem executado**.
  `agent_cli.rs` roda essa pergunta única.
- `project_context.rs` (ADR 0035): o `@tarefa` e o `@git` do seletor de contexto, só do token mestre; do git sai
  branch, commit e caminhos, **sem o conteúdo**.
- `webhook.rs`, `mcp_client.rs`, `usage.rs`, `token.rs`: regras no `//!` de cada um.
  O core continua sem rede: HTTP de saída fica no daemon.

### `crates/cli`

`main.rs` (clap), `client.rs` (HTTP + WebSocket, token de `AV_TOKEN` ou do arquivo `token`; sobe o daemon se
preciso), `render.rs` (funções puras que devolvem `String`), `watch.rs` (`av watch`) e filtros puros em
`args.rs`. `mode.rs` são os modos do `av run --mode` (não mudam a autonomia), `session_hook.rs` recebe os
hooks das CLIs sem alterar o turno do agent e `docs.rs` gera a referência. IDs aceitam prefixo. Comandos em
`docs/referencia/cli.md`.

### `app/` (frontend)

- `src/api.ts`: cliente HTTP com o token mestre (no desktop, pelo comando `daemon_token`, buscado por
  `api.ready()`; no navegador, pelo proxy `/api` do Vite). Todo `new WebSocket` do daemon passa
  `api.wsProtocols()`. Reexporta os tipos gerados de `src/bindings/core.ts` (**não edite esse arquivo**).
- `src/lib/daemon.ts`: hooks TanStack Query. **O WebSocket do daemon só atualiza o cache do Query; não crie
  estado paralelo.**
- `src/router.tsx` + `router-search.ts`: TanStack Router com hash history. Telas secundárias entram por
  `lazyScreen`. Em `vite.config.ts` (`codeSplitting.groups`) não ponha o que só carrega sob demanda (Monaco,
  xterm, linguagens do Shiki), senão vira carga da abertura.
- `src/components/`: uma tela, diálogo ou peça por arquivo, com o nome do componente; ache pelo nome
  (`rg -l NomeDoComponente app/src`). Regras puras ficam em `src/lib/` com testes ao lado.
- Janelas de ferramentas (`lib/tool-windows.ts`, `components/workbench/`): **a tela atual (`<Outlet />`)
  nunca muda de lugar na árvore**; janelas entram e saem como painéis irmãos e a tela cheia esconde o `main`
  sem desmontá-lo. Janela nova: spec em `TOOL_WINDOWS`, ícone e ação em `TOOL_WINDOW_UI`, ação de alternar em
  `lib/app-actions.ts` e conteúdo no `router.tsx`.
- Ações e atalhos (`lib/actions.ts`, `lib/app-actions.ts`, `lib/actions/`, `lib/keymap.ts`): **não crie listener
  de `keydown` global**; defina uma ação (aparece na paleta, na ajuda e em Configurações → Atalhos) e trate com
  `useActionHandler(id, run)`. Operação sobre um alvo (tarefa...) é declarada uma vez, com alvo só de dado, e
  executada pelo host do domínio (`TaskActionHost`); botões e menus usam `ActionButton`/`MenuItems`. Escopo vem
  de `data-scope` no foco e da rota. Detalhes em `docs/contribuir/desenvolvimento.md`.
- Quadro (`components/board/`, ADR 0024): três visões (`plan/`, `work/`, `executions/`) e o detalhe do item;
  a visão e o item abertos ficam na URL. Colunas e grupos são o estado, que é do daemon. Soltar um cartão só
  pede a ação; **não guarde ordem ou coluna de cartão no app.** No Trabalho só tarefas são cartões (feature e
  épico, só quando esperam o usuário), e trazer um item de fora é sempre ação explícita.
- Work items: o provedor é um id de texto, **nunca compare com uma lista fechada**; a apresentação de cada
  fonte fica em `lib/work-item-sources.ts`.
- Plugins e tokens: a lista dos escopos vem do daemon (`useApiScopes`, `GET /api/scopes`); não copie a lista
  no app.
- Mural ao vivo: ajudantes (subagents e subtarefas) ficam dentro do cartão do pai; não crie cartão solto
  para ajudante, a não ser pela opção do usuário.
- Tela de conversa (ADR 0072): `TaskView` serve a tarefa e o chat, e recurso novo entra nela; `ChatView` é a versão estreita do
  painel de baixo, da Ajuda e da conversa do projeto. Link para uma conversa sai de `conversationRoute` (`lib/chats.ts`), nunca
  de um `/tasks/` fixo. Lista ou número novo que junta tarefas segue `countChats` e pede `WITH_CHATS`. A sessão
  local é só lida: responder (`SessionComposer`) a continua como chat.
- Conversa (`lib/task-chat.ts`, `lib/transcript.ts`, `components/Composer.tsx`): o transcript é montado aos
  poucos a partir dos eventos do cache (`createTranscript`), e só a última mensagem muda de identidade a
  cada evento: mantenha assim, ou o `memo` das mensagens deixa de valer. A resposta parcial (`task_partial`)
  vive no cache (`keys.partial`), nunca gravada; a fila da conversa é do daemon (`Task.queue`).
- Links para arquivos na resposta (`lib/file-links.ts`, `components/FileLinks.tsx`): viram a tag `av-file` antes do filtro
  de endereços do Streamdown, que barraria `file:`; só abrem o que está nas pastas da tarefa.
- Markdown com Streamdown e código com Shiki (`lib/highlighter.tsx`); terminal com `xterm.js`.

### `app/src-tauri`

`main.rs` usa um daemon já rodando ou sobe o embutido (o `serve` do `av-daemon` numa task do runtime do
Tauri, no Linux e no Windows) e o desliga no `RunEvent::Exit`, que para os serviços e as CLIs pela árvore de
processos. `startup.rs` confere o display X11 antes do Tauri e conta por que o app não abriu. `links.rs`
(`open_url`) abre só `https://` (e `http://` em host local).

## Adicionar ou mudar um agent

Passa por todas as camadas; passo a passo em `docs/contribuir/adicionar-agent.md`:

1. `AgentKind` em `crates/core/src/model.rs` (`as_str`, `label`, `binary`) e a variável `AV_<NOME>_BIN`.
2. Um `Adapter` em `adapters/`, listado em `adapters::of`, com testes sobre um stream real em `fixtures/`. Entregue as ferramentas de
   orquestração (`Turn.orchestration`) sem pedir aprovação, com o token só por `AV_MCP_TOKEN`.
3. `catalog.rs` (modelos) e `resume_args` em `crates/daemon/src/terminal.rs`.
4. `cargo bindings` (o `AgentKind` do app é gerado), `AGENT_LABEL` e `AGENT_SHORT_LABEL` em `app/src/api.ts`,
   `AGENT_BRAND` em `app/src/lib/brands.ts` e os filtros (`SESSION_FILTERS`) em `ProjectSidebar.tsx`.
5. Leitura de sessões em `crates/core/src/sessions.rs`, se a CLI guardar histórico local.
6. `docs/referencia/autonomia.md`, `docs/referencia/paridade-entre-clis.md` (responda em `features.rs` e regere) e `docs/comecar/instalacao.md`.

## Armazenamento

As tabelas e o que cada uma guarda estão em `docs/conceitos/armazenamento.md`. Regras:

- **Daemon (fonte da verdade):** SQLite via `rusqlite` (WAL) em `crates/core/src/store.rs`. Uma conexão grava
  (`conn()`) e várias só leem (`read()`): use `read()` em todo método que só lê. As rotas chamam o `Manager`
  por `blocking` (`spawn_blocking`).
- Toda gravação de tarefa passa por `upsert_task`, que grava o feed `task_changes` na mesma transação; nada
  grava `tasks` por fora.
- Índices sobre expressões JSON: a consulta precisa usar a expressão idêntica à do índice para ele valer.
- Mudanças de esquema usam `CREATE TABLE IF NOT EXISTS` no `open`. **Bancos existentes precisam continuar
  abrindo.**
- **App:** `localStorage` só para preferências de UI (chaves `av.*`; a lista de quem
  guarda o quê está em `docs/conceitos/armazenamento.md`, e chave nova entra lá). **Nunca guarde tarefas, projetos ou histórico ali**; eles vêm da API.

## Configurações

Ao criar ou mudar uma funcionalidade, veja se ela tem alguma escolha que o usuário pode querer
diferente: um padrão, um limite, um comportamento opcional, um detalhe visual. **Sempre que for
útil, crie a configuração junto com a funcionalidade**, em vez de deixar o valor fixo no código.
Não crie configuração para o que só tem uma resposta certa.

- **Preferência do app** (aparência, padrões de delegação, o que a barra lateral mostra):
  campo em `UserSettings` e `DEFAULT_SETTINGS` (`app/src/lib/user-settings.ts`, com validação
  na leitura), uma entrada em `SETTINGS` (`app/src/lib/settings-registry.ts`: seção, bloco, rótulo e
  controle; a linha, a busca, a paleta e o restaurar saem dela), textos em `en` e `pt` e teste em
  `app/src/settings*.agent.test.tsx` (um arquivo por assunto). Controle que não cabe numa linha vai em `components/settings/custom.tsx`;
  bloco com estado no daemon, em `components/settings/panels.tsx`. Se nenhuma seção servir, crie uma.
- **Comportamento do daemon** (caminhos, limites, binários): variável `AV_*` lida na subida,
  com um padrão que funcione sem configurar nada, documentada em `docs/referencia/ambiente.md` (o teste
  `cargo test -p av-daemon --test docs` falha se uma `AV_*` do código faltar ali). Mostre o valor em uso na
  aba Sistema: campo em `GET /api/system` e nome em `PANEL_ENV` (`crates/daemon/src/routes/system.rs`), em
  `SystemInfo` (`app/src/api.ts`, conferido por teste), uma linha em `SYSTEM_FIELDS` (`lib/system-fields.ts`) e o
  valor no grupo dela (`components/settings/system/`).

## UI SDK (`app/`)

- A linguagem visual (tokens, temas, tipografia, componentes e o que evitar) está no `DESIGN.md`, na raiz.
- Antes de usar ui-sdk, siga a skill `ui-sdk` (`.claude/skills/ui-sdk`) e leia
  `app/node_modules/@ui-sdk/react/docs/llms.txt`. Os componentes ficam em `docs/components/<nome>.md`.
- Para criar um componente que o ui-sdk não oferece, procure por título em
  `app/node_modules/@ui-sdk/react/docs/core.md` e leia `rendering.md` ao lado.
- Estilo: `@ui-sdk/core/web.css` na camada `components` (`app/src/index.css`) + Tailwind v4 para
  layout. Use os tokens de cor do tema (`text-muted-fg`, `border-line`, `bg-muted`,
  `text-failed`, `primary`...), não cores fixas: temas e cor de destaque são configuráveis.
  Os cantos também são configuráveis: as classes `rounded-*` seguem `--ui-radius`. Use `rounded-pill` para
  pílulas e pontos, nunca `rounded-full`, que fica redondo mesmo com cantos retos.
- Cores de marca dos provedores de IA: `app/src/lib/brands.ts` + tokens `--brand-*` em `index.css`. Use
  `data-brand` com `text-brand`/`bg-brand` (ou `AgentChip`/`BrandDot`) em vez de cores fixas por agent.
- Ícones: `lucide-react`, sempre com `aria-hidden` e rótulo acessível no controle.

## i18n

- i18next com `keySeparator: false`. Textos em `app/src/locales/*.ts`, um arquivo por área
  (`foundation`, `home`, `projects`, `task`, `bots`, `bot-links`), cada arquivo com `en` e `pt`. **Toda chave nova vai nos dois idiomas**; plurais em pt precisam
  de `_one`, `_many` e `_other`.
- Nada de texto visível fixo em componente. Datas, números e moeda passam por
  `app/src/lib/format.ts`, que segue o idioma ativo.

## Testes e verificação

```sh
cargo test                     # core (adapters + manager com CLI falsa) e daemon
cargo clippy --all-targets
cd app && pnpm test            # vitest + jsdom
cd app && pnpm typecheck       # tsc -b (pnpm build também roda)
```

- O CI (`.github/workflows/ci.yml`) roda isso em todo push na `master`, em todo PR e na fila de merge
  (`merge_group`), com `-D warnings`. Em PR, um push novo cancela a execução anterior; na `master`, não.
  Um warning novo do Rust quebra o CI. O CodeQL (`codeql.yml`) analisa Rust só na `master` e toda semana. Release e versão: `docs/contribuir/release.md`. Quando a versão já estiver definida, inclua `python3 scripts/release-version.py X.Y.Z` no último PR da funcionalidade.
- Testes de UI ficam em `app/src/*.agent.test.tsx` e rodam em pt-BR: use os textos em português nas
  consultas. Usam `createAgent` do ui-sdk (`agent.act`) e Testing Library, com `api.*` mockado via
  `vi.spyOn`. Popovers como `Menu` funcionam melhor com `fireEvent` + `findByRole("menuitem")`.
- `app/src/test/setup.ts` cobre lacunas do jsdom que o ui-sdk usa. Se um componente novo quebrar no jsdom,
  complete ali.
- `app/src/test/fixtures.ts`: valores padrão dos campos que o daemon sempre envia (`taskDefaults`...).
  Fixture nova espalha o objeto e define só o que importa; campo novo obrigatório num tipo gerado entra ali.
- Testes de sandbox pulam sem sandbox, menos com `AV_REQUIRE_SANDBOX=1` (o CI).
- Ao mudar comportamento visível, atualize ou crie o teste correspondente e rode só os testes
  relacionados à mudança: `pnpm typecheck` + `pnpm vitest run src/<arquivo>.agent.test.tsx` no frontend, ou
  `cargo test -p <crate> <filtro>` no Rust. Não rode a suíte inteira (`pnpm test`, `cargo test`) a menos que
  o usuário peça; o CI roda tudo.

## Pull requests

- Ao abrir ou atualizar um PR, leia [o modelo do repositório](.github/pull_request_template.md)
  e confira o diff completo contra a branch de destino. Preencha a descrição em português, inclusive
  ao usar a CLI ou a API. Com `gh pr create`, passe o texto preenchido por `--body-file`.
- Use os [exemplos preenchidos](docs/contribuir/pull-requests.md) para ajustar o detalhe ao impacto.
  Informe no resumo qualquer ação exigida na atualização. Para correções, registre como reproduzir o
  erro e qual teste o detecta. Para mudanças maiores, explique a decisão, o risco e onde revisar.
- Preencha a validação com comandos e resultados observados. Identifique simulações e lacunas.
  Marque apenas verificações realizadas. Não copie resultados dos exemplos nem antecipe o CI.
- Remova comentários de orientação e seções vazias. Ao editar um PR existente, preserve as
  contribuições de outras pessoas, os vínculos com issues e as informações que continuam válidas.

## Convenções

- Comentários, nomes de testes, documentação e mensagens de commit em **português**. Commits no
  formato Conventional Commits (`feat:`, `fix(app):`, `docs:`...).
- Agents de IA devem assinar os commits que criarem ou editarem como co-autores, adicionando o
  trailer `Co-Authored-By: <Nome> <email>` no fim da mensagem, usando o endereço `noreply` oficial
  do agent/bot no GitHub para vincular o perfil sem associar terceiros (ex.:
  `Co-Authored-By: Antigravity <334007313+antigravity-for-github[bot]@users.noreply.github.com>`,
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`).
- Rust edition 2024, workspace com dependências compartilhadas em `Cargo.toml`.
- O frontend usa o alias `@/` para `app/src`.
- Mantenha `docs/` em dia quando mudar comandos, rotas, variáveis de ambiente ou comportamento
  visível ao usuário: atualize a página do assunto no mesmo commit (cada fato mora numa página só; as
  outras linkam). Rota nova entra em `docs/referencia/api-rest.md`, com o caminho exatamente como no
  `.route(...)` (o teste `--test docs` do daemon confere). `docs/referencia/cli.md`, `mcp.md` e
  `atalhos.md` são conferidas pelos testes. Para regerar, prefixe com `UPDATE_REFERENCE_DOCS=1` o
  comando da página: `cargo test -p av referencia_da_cli_em_dia`, `cargo test -p av-core
  referencia_mcp_em_dia` ou `pnpm vitest run src/docs-atalhos.test.ts` (em `app/`). Commite o resultado. O
  `README.md` fica curto (o que é, começo rápido e links).
