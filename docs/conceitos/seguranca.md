# Segurança

O modelo de ameaça do agent-vision: o que ele protege, de quem e com quais regras. Vale para quem usa
(o que esperar) e para quem contribui (o que não pode ser afrouxado).

## O que se protege

O daemon dispara processos com acesso ao seu disco: os agents, os terminais (inclusive um shell solto)
e os serviços dos projetos. Quem conseguir falar com a API dele consegue rodar comandos como você.
Por isso a proteção principal é **quem alcança o daemon**. As outras regras limitam o estrago de
conteúdo que o daemon lê mas não controla.

| Ativo | Risco |
| ----- | ----- |
| A API do daemon (`127.0.0.1:7317`) | Executar comandos, ler e gravar arquivos, apagar tarefas. |
| Os arquivos dos projetos e das worktrees | Leitura ou escrita fora das pastas que o usuário cadastrou. |
| As pastas das CLIs (`~/.claude*`, `~/.codex`, `~/.omp`) | Corromper o histórico ou a configuração das CLIs. |
| Os logins do `gh`, do `az` e do code-index | Vazamento de token. |

## De quem

- **Outras máquinas da rede**: não devem alcançar a porta.
- **Sites abertos no navegador**: uma página qualquer pode tentar mandar requisições para
  `127.0.0.1` (CSRF) ou apontar um domínio dela para `127.0.0.1` (DNS rebinding).
- **Conteúdo não confiável**: arquivos dos projetos (que agents e terceiros editam), a configuração
  dos repositórios git, a resposta do servidor do code-index e caminhos vindos do cliente.

O usuário local e os agents que ele mesmo delegou são confiáveis dentro da autonomia escolhida (ver
[Autonomia](../referencia/autonomia.md)); o agent-vision não é uma sandbox contra eles.

## Como

### Quem alcança o daemon

Checagens em `crates/daemon/src/lib.rs` (`guard`), aplicadas a todas as rotas, inclusive WebSockets e
`/mcp/{task}`:

- **Só `127.0.0.1` por padrão.** `AV_ADDR` muda o endereço (ver [Ambiente](../referencia/ambiente.md)).
- **`Host` local**, contra DNS rebinding: só `localhost`, `127.0.0.1` e `::1`; outro `Host` responde
  403. A checagem vale quando o daemon ouve em loopback; com `AV_ADDR` fora de loopback ela é desligada,
  e a porta fica exposta a quem alcançar aquele endereço.
- **`Origin` numa lista permitida**: uma requisição sem `Origin` (a CLI) passa; com `Origin`, só as
  conhecidas (Vite dev em `http://localhost:1420` e `http://127.0.0.1:1420`, e as do Tauri). Outra
  origem responde 403. Para adicionar origens, use `AV_ALLOWED_ORIGINS`.

Não afrouxe essas checagens.

### Só pastas que o daemon conhece

- **Abrir no editor** (`crates/daemon/src/editor.rs`) só abre pastas de tarefas e projetos que o
  daemon conhece, pelo id, nunca um caminho vindo do cliente.
- O **terminal** com shell solto só abre em pastas de projetos cadastrados ou de worktrees de tarefas
  (`known_dir` em `routes/terminals.rs`; outra pasta responde 403).
- Os **arquivos da tarefa e do projeto** (`crates/daemon/src/files.rs`) só leem e gravam dentro da
  pasta, sem seguir links simbólicos, com tamanho e quantidade de entradas limitados (ver
  [Arquivos da tarefa](../guias/arquivos-da-tarefa.md)). `resolve-source` confere o caminho com as
  mesmas regras.
- Um **serviço** só roda com a pasta e o `env_file` dentro do projeto.

### Conteúdo não confiável

- **Projetos**: o conteúdo de um projeto não é confiável. As sugestões de serviço leem arquivos com
  leitura limitada (`ProjectFiles`) e o comando é sempre montado pelo perfil de linguagem, nunca
  copiado do projeto (ver [Adicionar perfil de serviço](../contribuir/adicionar-perfil-de-servico.md)).
- **Git com `git2`**: o daemon usa a libgit2 (vendorizada), nunca o binário `git`. O `git status`
  do binário executa comandos da configuração do repositório (`core.fsmonitor`, filtros), e os agents
  editam essas pastas.
- **code-index**: a resposta do índice não é confiável. O daemon só aceita campos conhecidos, com
  tamanho limitado.
- **URL de saúde dos serviços**: só host local, conferido de novo antes de cada consulta, sem
  redirecionamento nem proxy.
- **Links no app desktop**: o comando `open_url` (`app/src-tauri/src/links.rs`) só abre `https://` e,
  para a porta de um serviço, `http://` em host local.

### Saídas de rede

O `av-core` não faz rede. O daemon faz requisições HTTP em só três lugares:

- **Webhook** (`crates/daemon/src/webhook.rs`): o POST de fim de tarefa, para a URL que o usuário
  configurou ([Webhook](../guias/integracoes/webhook.md)).
- **code-index** (`crates/daemon/src/code_index.rs`): o servidor configurado, com o login do
  `code-index login`, que o daemon lê e não guarda.
- **Saúde dos serviços** (`crates/daemon/src/service.rs`): só host local, como descrito acima.

GitHub e Azure DevOps passam pelas CLIs `gh` e `az`, que já têm o login; o daemon roda essas CLIs e
não guarda tokens. As CLIs dos agents falam com os provedores por conta própria.

### Pastas das CLIs e segredos

- **Sessões das CLIs são somente leitura.** O daemon lê as sessões do Claude Code, do Codex e do Oh My
  Pi só dentro dos projetos cadastrados e nunca escreve nessas pastas. A única exceção é o statusline
  do Claude Code, e só quando o usuário pede pelo botão (ver [Statusline](../guias/statusline.md)).
- **O daemon não guarda tokens.** GitHub e Azure DevOps passam pelas CLIs `gh` e `az`, que já têm o
  login. O token do code-index vem do ambiente ou do arquivo do `code-index login`, nunca é salvo no
  banco, não sai nas respostas da API e não chega à CLI do agent: o daemon repassa as chamadas MCP com
  o token.

### Entre agents

Uma tarefa só alcança as próprias subtarefas, e a autonomia de uma subtarefa nunca passa da do pai.
Uma tarefa que só lê não recebe as ferramentas de delegação nem consegue chamá-las pelo nome. Ver
[Orquestração](../guias/orquestracao.md) e [MCP](../referencia/mcp.md).
