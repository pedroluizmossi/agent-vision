# `crates/daemon` (`av-daemon`)

Servidor HTTP/WebSocket local (`axum` em `127.0.0.1:7317`), terminais PTY, MCP e hospedeiro de plugins.
O core continua sem rede: HTTP de saída fica no daemon. **Leia o `//!` de cada módulo antes de mexer.**

## Segurança, rotas e escopos

- `lib.rs`: `router()` junta as rotas e aplica as camadas; `Config::from_env()`; a segurança (`guard`): só
  `127.0.0.1`, `Host` local (contra DNS rebinding), `Origin` numa lista permitida e o token mestre em toda
  rota menos `GET /api/health` e as páginas fixas `GET /api/preview-frame` e `GET /api/mcp-app-frame` (`Authorization: Bearer`, ou o subprotocolo `av.token.<token>` no WebSocket;
  os handlers de WebSocket respondem `.protocols(["av.v1"])`). **Não afrouxe essas checagens: o daemon
  executa processos com acesso ao disco.** Detalhes em `docs/conceitos/seguranca.md`. Nos testes,
  `Config::for_tests()` (com `TEST_TOKEN`) e o helper `call` (`tests/mod.rs`), que manda o token; teste novo de rota
  vai no arquivo do assunto em `src/tests/`.
- `routes/`: handlers por assunto, cada um com `pub(crate) fn routes()`; helpers comuns em `routes/mod.rs`
  (`blocking`, `respond`, `error`, `manager_error`). Rota nova vai no arquivo do assunto e entra em
  `docs/referencia/api-rest.md` com o caminho exato do `.route(...)` (conferido por `cargo test -p av-daemon --test docs`).
  **Rota nova precisa de uma decisão na tabela de escopos** (`scopes.rs`, `ROUTES`): com a linha, tokens com
  escopo e plugins a alcançam; sem ela, só o token mestre. O que abre shell, lê ou grava o **conteúdo** de arquivos ou mexe em
  configuração do daemon fica sem linha. Nomes de arquivos têm escopo próprio (`files:read` e `files:write`, ADR 0095). A exceção é a pesquisa (ADR 0097): `files:search` devolve linhas e `files:replace` troca o texto delas, sempre sem o que o git ignora.
- `routes/ws.rs`: o barramento. Erros do `Manager` saem com `code` (`ManagerError::code`), que o app traduz
  em `api.ts`.
- Arquivos, imagens e prévia de painéis: o daemon serve imagem e anexo com `nosniff` e `FILE_CSP` (`routes/mod.rs`), e HTML/script de painel do agent só roda na página isolada de `routes/panels.rs`, e a interface `ui://` de um plugin ou servidor MCP, na de `routes/mcp_apps.rs` — **não afrouxe a CSP delas**.

## MCP, conexões e ferramentas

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
- `assistant_tools.rs` + `routes/assistant.rs` (ADR 0039): ferramentas do assistente como fonte MCP da conversa
  dele, a `approval_request` das execuções de bot (ADR 0109) e as rotas de nível e de resposta aos pedidos, **todas só do token mestre**.
- `problem_facts.rs`: os fatos do daemon para `av_core::problems` (CLIs dos plugins, editor, sandbox, benchmarks). Aqui só se junta o fato; a regra
  é do core.
- `direct_tools.rs`: ferramentas da orquestração direta (ADR 0076) como fonte MCP, só enquanto ela não tem plano aprovado.

## Plugins e sandbox

- `plugins/` + `sandbox/`: plugins (ADR 0011, protocolo em `docs/referencia/plugins.md`). **Nenhum caminho
  abre processo de plugin sem `sandbox::command`**, e o encerramento é por `sandbox::stop`. O manifesto é
  conteúdo não confiável. A `meta` `<id>.by = "plugin"` só o daemon grava. Rotas `/api/plugins*` só com o
  token mestre. **Só os oficiais compilados (`embedded.rs`) rodam sem sandbox e já ligados**: o id deles é reservado e
  nada em disco vira um. `http.rs` faz a requisição do plugin e põe a credencial, **só para o domínio liberado, sem
  seguir redirecionamento com o login**: o token nunca vai para o plugin, o log ou a resposta.
- `packages/` (ADR 0099 a 0102): a loja. As imagens da vitrine só saem por `GET /api/store/media/{sha256}`, conferidas. Servidor MCP, skill, preset e workflow viram itens do usuário pelo `Manager`
  (`manager/packages.rs`), e a atualização não troca o que ele editou. Aparência fica em `<dados>/packages`; **o plugin vai para a pasta dos plugins pelo `Registry`, sempre
  desligado**, e só é trocado se a pasta está como a loja ou o app a deixou. Rotas só do token mestre.
- `plugins/local.rs` + `plugins/cli.rs` (ADR 0074): os pedidos `server/*` e `cli/run`, **só dos oficiais**: o servidor do próprio usuário
  e a CLI dele (ai-memory e Code Index). O plugin recebe o endereço, nunca o token, e a pasta é a que o daemon pôs no contexto. O que
  sabe de cada serviço fica no plugin: **nada de `if` por id no daemon, no core ou no app**.
- `machines/` + `routes/machines.rs` + `routes/machine_grants.rs` (ADR 0125 e 0126, com `av_core::machines` e `av_core::remote`): a ligação com outros computadores. **É a única porta aberta à rede, à parte da API e
  desligada por padrão**: nenhum token de uma vale na outra, o certificado é conferido pela impressão antes de qualquer segredo sair, e a máquina só responde
  métodos de uma lista. Regras no `//!`.
- `machines/remote.rs` + `routes/remote_tasks.rs` (ADR 0126): as tarefas que este central pede às máquinas. **Grava-se antes de enviar, e o aviso da máquina é só
  dica**; a fila e a cópia são do core (`store/remote_tasks.rs`). Rotas só do token mestre.
- `machines/code.rs` (ADR 0127, com `av_core::git::pack` e `manager/remote_code.rs`): os commits dos passos de workflow, aos pedaços. **O motor diz o que trocar, e o
  pacote só entra no projeto depois de conferido**: nenhuma branch muda.
- `plugins/programs.rs`: o programa que um oficial deixa aberto (`process/*`, o Chrome do Navegador). **Só existe dentro da sessão do plugin.**

## Terminais, serviços e vigias

- `launch.rs` (ADR 0112): abrir o daemon como processo próprio, para a CLI (solto) e o app (pelo systemd do usuário, se houver). **Quem o abre não pode levá-lo
  junto ao sair, e ele não herda nada de quem o abriu além do ambiente.**
- `av_cli.rs` (ADR 0119): o `av` que as CLIs abrem. O daemon do app mantém uma cópia do que veio no pacote, e **ninguém abre o da pasta do app**, que o
  instalador precisa trocar. Um binário só toma o lugar do outro depois de rodar.
- `logging.rs` + `logging/`: o log em arquivo do daemon e do app, a leitura dele e o registro dos pedidos recusados. **Mensagem da
  conversa, conteúdo de arquivo e a busca de um pedido nunca vão para o log**; texto que vem de uma CLI passa por `redaction::redact` antes.
- `editor.rs`: só abre pastas de tarefas e projetos que o daemon conhece, nunca um caminho vindo do cliente.
- `terminal.rs`: shell solto só em pastas que `known_dir` aceita (projetos e worktrees). O "Executar" da conversa (`terminal/run.rs`,
  ADR 0068) escreve num shell livre: **conferir e escrever é uma operação só (`Pty::type_if`), e na dúvida ele não está livre**
  (`shell_line.rs`). Só o clique o pede, e o comando nunca vai para log. O fim e a saída dele (`terminal/capture.rs`) aparecem no bloco e vão ao
  agent sozinhos ou com a próxima mensagem do usuário (`terminal/report.rs`), **só com o token mestre**. O terminal que ninguém abriu fecha parado (`terminal/watch.rs`).
- `service.rs`: execução dos serviços; a URL de saúde só aceita host local. O mesmo serviço roda também na worktree
  de uma tarefa isolada (ADR 0037): cada execução tem a própria chave (`run_id`), e a da tarefa acaba com a worktree.
- `service_tools.rs` (ADR 0032): serviços como ferramentas MCP das tarefas e do terminal (a tarefa isolada opera a execução da worktree dela, ADR 0037). **O agent só opera os
  serviços que o usuário cadastrou**: nada ali cria ou edita um (`service_propose` só confere e devolve um rascunho), e o log passa pelo filtro de segredos.
- `service_assist.rs` (+ `av_core::service_assist`): o "Configurar com IA" do diálogo de serviço, um job que pergunta a uma CLI só leitura e devolve um rascunho; **nada é salvo nem executado**. `agent_cli.rs` roda essa pergunta única.
- `task_pulls.rs` (ADR 0038): vigia dos pull requests das tarefas (`AV_TASK_PR_WATCH_SECS`); só consulta.
- `presence.rs` (ADR 0107): se alguém olha o app e o compasso das vigias. **Vigia nova que só alimenta a tela usa `Pace`**; a que alguém espera, não.
- `routes/code.rs` (+ `av_core::providers::code`): visão do código de um projeto (capacidade `code_insights`).
- `routes/speech.rs` (+ `av_core::providers::speech`, ADR 0117): o ditado reconhecido por um plugin (capacidade `speech`). O áudio fica só em memória.
- `work_watch.rs` (+ `av_core::work_watch`): vigia dos work items (`AV_WORK_WATCH_SECS`); **tudo só em memória**.
- `bots.rs` + `routes/bots.rs` (ADR 0034): recebem os gatilhos e expõem o cadastro de bots e vínculos (`AV_BOT_PR_WATCH_SECS`). Rotas só do token mestre.
- `scheduler.rs` + `routes/schedules.rs` (ADR 0034): relógio dos agendamentos (a cada 15 s, `AV_SCHEDULES`). `routes/avatars.rs`: envio e leitura de avatares, só do token mestre.
- `project_context.rs` (ADR 0035): `@tarefa` e `@git` do seletor de contexto, só do token mestre; do git sai branch, commit e caminhos, **sem o conteúdo**.
- `mcp_client.rs`, `usage.rs`, `token.rs`: regras no `//!` de cada um.

## Variáveis de ambiente (`AV_*`)

Toda variável `AV_*` lida na subida precisa ter um padrão que funcione sem configurar nada e:

1. Ser documentada em `docs/referencia/ambiente.md` (conferido por `cargo test -p av-daemon --test docs`).
2. Aparecer na aba Sistema: campo em `GET /api/system` e nome em `PANEL_ENV` (`routes/system.rs`), espelhada em `SystemInfo` (`app/src/api.ts`), linha em `SYSTEM_FIELDS` (`app/src/lib/system-fields.ts`) e valor no grupo dela (`app/src/components/settings/system/`).
