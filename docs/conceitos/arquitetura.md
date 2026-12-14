---
id: arquitetura
title_en: Architecture
category: concepts
order: 10
icon: Network
keywords: ["daemon", "backend", "WebSocket", "métricas", "SQLite", "MCP", "worktree", "eventos", "adaptadores", "cache", "reconexão"]
---

# Arquitetura

## Visão geral

<!-- av:interactive arquitetura -->

O agent-vision coordena as CLIs de agents que você usa no seu computador. Depois de enviar
uma tarefa, você pode fechar o navegador e voltar mais tarde. O **daemon** continua
executando o trabalho, o **SQLite** conserva o histórico e o app recupera a conversa. Se o daemon
estiver embutido na janela desktop, fechar essa janela também encerra o daemon.

<!-- av:static -->

Veja os diagramas de [daemon](../diagramas/arquitetura-do-daemon.html),
[app desktop](../diagramas/arquitetura-do-app.html) e [turno](../diagramas/turno-de-uma-tarefa.html)
no navegador a partir de um clone. O [catálogo](../diagramas/README.md) reúne as fontes e revisões.

<!-- /av:static -->

## Explorar o mapa

Na central do app, escolha uma peça ou uma seta. O inspetor mostra as conexões, a referência no
código e, quando há dados de exemplo, os campos selecionados do pedido ou da resposta.
Use **Explorar por dentro** em **App · av**, **Daemon · REST** ou **Manager** para mudar de nível.
Clique no caminho acima do mapa para voltar. O seletor no alto permite navegar pelo teclado.
Arraste o fundo para mover a vista e use os controles para ampliar, centralizar ou ocupar a tela.
Em [Quem fala com quem](#quem-fala-com-quem) e [De uma tarefa a um processo e de volta](#de-uma-tarefa-a-um-processo-e-de-volta),
abra **Diagrama original · Mermaid** para ver todas as conexões ou a sequência completa em tela cheia.

Em **Simular**, escolha **Enviar mensagem**, **Criar tarefa** ou **Delegar subtarefa**.
Avance etapa a etapa ou reproduza a sequência na velocidade desejada. Os exemplos são fictícios.
A simulação não chama uma CLI nem modifica o projeto.

Em **Ao vivo**, os indicadores mostram o daemon local inteiro e se atualizam a cada cinco segundos.
O número de ouvintes inclui outros clientes conectados ao barramento. A lista mostra apenas o tipo e
a hora de recebimento das seis mensagens mais recentes observadas enquanto esse modo está aberto.
O mapa mostra as relações entre componentes. As setas animadas pertencem à simulação.

## Componentes

| Parte | Crate / pasta | O que faz |
| ----- | ------------- | --------- |
| Core | `crates/core` (`av-core`) | Modelo de domínio, adapters de cada CLI (montam a invocação e normalizam o JSONL em eventos), persistência SQLite e o `Manager`, dono do ciclo de vida das tarefas. Não tem rede. |
| Daemon | `crates/daemon` (`av-daemon`) | Expõe o `Manager` por HTTP (REST) e WebSocket em `127.0.0.1:7317` (axum). Também roda os terminais PTY, os serviços, o servidor MCP de orquestração, o webhook e a integração com o code-index. **É o dono dos processos.** |
| CLI | `crates/cli` (`av`) | Cliente HTTP + WebSocket do daemon. `av daemon` sobe o daemon; `av run` sobe um em segundo plano se nenhum responder. |
| App | `app/` | Frontend React + Vite. Fala com o daemon por HTTP e WebSocket, no desktop ou no navegador. |
| Shell Tauri | `app/src-tauri` | Janela desktop do app. Usa um daemon que já esteja rodando ou sobe um embutido, que termina junto com o app. |

### Do cache até a conversa

Ao abrir uma tarefa, o roteador escolhe a tela e o TanStack Query fornece os eventos. O app
constrói o histórico incrementalmente. Quando a última mensagem cresce, as anteriores conservam
a identidade e podem continuar renderizadas. O Streamdown exibe o Markdown e o Shiki destaca o código.

Veja [Por dentro do Chat](../guias/app/chat.md#por-dentro-do-chat) para acompanhar o envio de uma
mensagem com contexto e [os guias do app](../guias/app/README.md) para descobrir as outras telas.

## Quem fala com quem

O app pede uma ação por HTTP e pode receber dezenas de atualizações pelo WebSocket. Quando o
próprio agent precisa de ajuda, ele chama uma ferramenta MCP. Compare os caminhos abaixo.

<!-- av:interactive canais -->

<!-- av:diagram -->

```mermaid
flowchart LR
    subgraph clientes[Clientes]
        cli["av (CLI)"]
        app["app (React)<br/>Tauri ou navegador"]
    end

    subgraph daemon["daemon (127.0.0.1:7317)"]
        api["REST /api/*"]
        ws["WebSocket /api/ws"]
        mcp["MCP /mcp/{id da tarefa}"]
        pty["PTY<br/>terminais e serviços"]
        host["hospedeiro de plugins"]
        mgr["Manager (av-core)"]
        bus(("barramento"))
    end

    db[("SQLite")]
    clis["claude / codex / omp / agy"]
    tui["TUI do agent ou shell"]
    svc["serviços do projeto"]
    hist["histórico local das CLIs<br/>(somente leitura)"]
    plugin["plugins<br/>(no sandbox)"]
    ext["gh / az / code-index / webhook"]

    cli -- HTTP --> api
    app -- HTTP --> api
    cli -- WebSocket --> ws
    app -- WebSocket --> ws
    api --> mgr
    mgr --> db
    mgr -- "stdin: prompt<br/>stdout: JSONL" --> clis
    clis -- "ferramentas de orquestração" --> mcp
    mcp --> mgr
    mgr --> bus
    bus --> ws
    pty --> tui
    pty --> svc
    app -- "WebSocket do terminal" --> pty
    mgr -. lê .-> hist
    host -- "JSON-RPC no stdin/stdout" --> plugin
    host -- "api (Caller::Plugin)" --> api
    host -- "feed de mudanças" --> mgr
    mcp -- "ferramentas do plugin" --> host
    daemon -.-> ext
```

<!-- /av:diagram -->

| Canal | Quando usar | Referência |
| --- | --- | --- |
| HTTP | Consultar o estado atual ou pedir uma mudança ao daemon | [API REST](../referencia/api-rest.md) |
| WebSocket | Acompanhar avisos do barramento ou conectar ao canal de um terminal | [WebSocket](../referencia/websocket.md) |
| MCP | Consultar ferramentas e delegar a partir de uma tarefa | [Ferramentas MCP](../referencia/mcp.md) |
| JSON-RPC por stdio | Comunicar o hospedeiro com um plugin aprovado | [Protocolo de plugins](../referencia/plugins.md) |

### Por que o texto do terminal não aparece como uma mensagem

O Runner recebe registros estruturados da CLI e os transforma em eventos de tarefa. Um terminal
interativo precisa preservar a posição do cursor, cores e teclas. Por isso o daemon mantém um
pseudo-terminal (PTY) e transmite sua saída ao xterm.js em um canal separado. Reconectar esse
canal recupera a saída recente disponível em memória. Reabrir uma tarefa consulta o histórico
gravado no SQLite.

### Onde entram os sistemas externos

O core concentra as regras de domínio. O daemon faz as chamadas de rede do AV, integra
as CLIs `gh` e `az` e entrega notificações ao [webhook](../guias/integracoes/webhook.md).
As CLIs de agents se comunicam com seus próprios provedores. Ao consultar
[sessões anteriores](../guias/app/sessoes.md), o daemon lê o histórico local dos projetos
cadastrados sem modificar os arquivos das sessões.

## O daemon é o dono dos processos

A pergunta decisiva é **quem iniciou o daemon?** Uma janela desktop pode se conectar a um
daemon existente ou iniciar um embutido. Compare o que ocorre com uma tarefa em execução.

<!-- av:interactive processos -->

Se o daemon cair durante o trabalho, na próxima inicialização ele identifica as
[tarefas interrompidas](ciclo-da-tarefa.md#interrompidas-na-subida-do-daemon). A conversa gravada
continua disponível. Para escolher como iniciar o serviço, veja [Daemon e app](../comecar/daemon-e-app.md)
e a [decisão sobre a propriedade dos processos](../contribuir/decisoes/0001-daemon-dono-dos-processos.md).

## De uma tarefa a um processo e de volta

A resposta `201` confirma que o daemon aceitou uma tarefa nova. Ainda pode faltar uma vaga
para executar a CLI. Acompanhe o pedido **Liste os módulos** e veja em que momento cada parte
descobre que há trabalho, que a execução começou e que já existe uma resposta.

<!-- av:interactive turno -->

<!-- av:diagram -->

```mermaid
sequenceDiagram
    autonumber
    participant C as Cliente (app ou av)
    participant D as Daemon (rotas)
    participant M as Manager
    participant S as SQLite
    participant R as Runner
    participant CLI as CLI do agent
    participant W as WebSocket

    C->>D: POST /api/tasks (TaskSpec)
    D->>M: submit(spec)
    M->>M: prepare_spec: copia preset e instruções do projeto
    M->>S: grava a tarefa (queued)
    M-->>W: task_updated
    M->>R: tokio::spawn(runner.run)
    D-->>C: 201 com a tarefa
    R->>R: esperas: horário, dependência, pausa, vaga
    R->>S: user_message (o prompt do turno)
    R->>CLI: build_invocation → spawn (prompt no stdin)
    R->>S: running
    R-->>W: task_updated
    loop cada lote de linhas do stdout (até 64)
        CLI-->>R: linhas JSONL
        R->>R: parse_line → EventKind
        R->>S: grava os eventos numa transação
        R-->>W: task_event
    end
    CLI-->>R: fim do processo
    R->>R: finish_turn: tokens e custo
    R->>S: review / completed / failed
    R-->>W: task_updated
    W-->>C: atualiza o cache do Query
```

<!-- /av:diagram -->

### Os adapters: `build_invocation` e `parse_line`

Cada CLI tem seu próprio protocolo. Na ida, `build_invocation` transforma a tarefa e o turno
em programa, argumentos, entrada e variáveis de ambiente. A prévia usa essa mesma montagem.
Na volta, `parse_line` interpreta uma linha e pode produzir vários eventos ou nenhum.
Compare como quatro CLIs representam uma resposta de texto.

<!-- av:interactive adaptadores -->

A mesma linha pode incluir texto e uso do modelo. O adaptador separa os blocos para a interface
exibir a resposta e o Runner contabilizar o consumo. Uma linha de controle sem conteúdo visível
pode encerrar uma etapa sem acrescentar uma mensagem à conversa.

O Runner usa os eventos normalizados para guardar a sessão, somar o uso e fechar o
[custo do turno](custos-e-limites.md). Um aviso de limite atualiza o estado do plano.
Linhas sem JSON ficam como `raw` para diagnóstico. Tipos de registro desconhecidos aparecem
em **Sistema → Formato dos logs**.

Em geral, continuar uma conversa retoma a sessão em outro processo. Com a
[sessão viva do Claude Code](ciclo-da-tarefa.md#sessão-viva-do-claude-code), o mesmo processo
pode receber mais de um turno. Para implementar outro protocolo, veja
[Adicionar um agent](../contribuir/adicionar-agent.md).

## O que fica no banco

A mesma tarefa tem um estado atual, uma sequência de eventos e um histórico de mudanças
de estado. Cada um responde a uma pergunta diferente. Compare o que acontece quando o agent
começa a trabalhar, escreve um trecho da resposta e termina a mensagem.

<!-- av:interactive persistencia -->

**Duas sequências independentes.** Em `events`, o número identifica a posição de um evento
dentro de uma tarefa. Em `task_changes`, o cursor percorre mudanças de várias tarefas. Uma
integração que acompanha o quadro usa o segundo. Para reconstruir uma conversa, use o primeiro.

**Uma edição enquanto o agent trabalha.** Imagine que você fixa uma tarefa no quadro enquanto
o Runner recebe a resposta. O campo `pinned` pertence ao usuário. A gravação do andamento
preserva esse campo, mesmo quando o Runner tinha uma cópia anterior da tarefa. Isso também
protege o título, as notas e a fila de mensagens.

O SQLite em modo WAL permite atender consultas enquanto o Runner grava lotes de eventos.
A ordem importa. O daemon confirma a gravação antes de avisar os clientes, para que uma leitura
imediata já encontre o evento. Consulte o [mapa das tabelas](armazenamento.md) para explorar
as chaves e as conexões de leitura e escrita.

## Como outra tarefa devolve o resultado

O daemon disponibiliza ferramentas à CLI de acordo com a tarefa. Claude Code e Codex usam a
configuração MCP da execução. O Oh My Pi recebe uma extensão. O Antigravity usa a ponte
`av mcp task` para encaminhar chamadas do protocolo local ao daemon.

O agent que escreve pede uma revisão a outro agent. A chamada `delegate` devolve o identificador
da subtarefa, e a revisão segue em paralelo. A subtarefa recebe o pedido do pai e trabalha com
sua própria conversa. Por isso, o pedido precisa dizer o que revisar e qual resposta entregar.

<!-- av:interactive subtarefa -->

Neste exemplo, o pai termina o turno enquanto a revisão está em curso. O vínculo entre os turnos
fica no banco. Quando a filha conclui, o Manager pode abrir outro turno do pai com o parecer.
Se o pai ainda estiver ocupado, a entrega aguarda. A resposta da filha e uma eventual mudança
nos arquivos seguem caminhos distintos. Veja [Orquestração](../guias/orquestracao.md) e
[o contrato de delegate](../referencia/mcp.md#delegate).

## Onde ficam as mudanças de código

Uma tarefa isolada começa no commit atual do projeto. O daemon cria uma branch e uma pasta de
trabalho próprias. As edições locais ainda sem commit ficam na pasta original. O agent pode
entregar uma resposta no Chat enquanto a alteração no código continua aguardando revisão.

No exemplo, o agent aumentou o tempo de espera de 10 para 30. Experimente mesclar, reinicie e
marque a opção de alterar a mesma linha no projeto. Tudo acontece na simulação local.

<!-- av:interactive revisao-git -->

Quando duas versões da mesma linha entram em conflito, o daemon mantém a worktree aberta para
que você possa resolver a divergência. Descartar remove a cópia isolada e suas alterações.
Veja [Revisar, mesclar e descartar](worktrees.md#revisar-mesclar-e-descartar) para entender
o que acontece com arquivos novos, commits e mudanças locais.

## O WebSocket só atualiza o cache

Você deixou uma conversa no evento 43. Enquanto a conexão estava indisponível, o daemon
gravou os eventos 44 a 48. Como recuperar o trecho sem repetir as primeiras 43 mensagens?

<!-- av:interactive recuperacao -->

### Quem percebe a lacuna

O WebSocket transporta tanto mensagens parciais quanto eventos persistidos. Quando a mensagem
definitiva chega, o app retira a parcial e acrescenta o evento na mesma atualização do cache.
Assim, o texto não desaparece entre duas renderizações.

Ao abrir a conversa, o app inclui a tarefa em `watch`. Ao conectar de novo, o cliente envia
a lista atual e recebe `watching` com o último número de cada tarefa acompanhada. Se o próprio
barramento ficar para trás, o daemon emite `resync`. Também dá para perceber uma lacuna em
plena conexão, quando chega o evento 45 logo depois do 43.

### Como a tela volta a ficar em dia

O app consulta `GET /api/tasks/{id}/events?after=43`. Aceita a sequência contínua que alcança
o evento anunciado e ignora o que já entrou no cache durante a consulta. Se o lote falhar ou
vier incompleto, relê a conversa. Quando chegam vários avisos durante a busca, a recuperação
acompanha o maior número informado para aquela tarefa.

As telas leem o mesmo cache do TanStack Query. Uma atualização de tarefa corrige o detalhe,
as listas e as contagens. Avisos de projetos, presets, sessões e serviços podem provocar
uma nova consulta. Veja o [protocolo WebSocket](../referencia/websocket.md) e a
[decisão de manter um cache único](../contribuir/decisoes/0009-websocket-so-atualiza-o-cache.md).

## Segurança da superfície local

O daemon escuta em `127.0.0.1` por padrão. A identidade que acompanha cada pedido define
quais operações estão disponíveis. Compare um cliente do usuário, uma integração com acesso
de leitura, um agent em execução e uma consulta pública de saúde.

<!-- av:interactive identidades -->

O hospedeiro também identifica cada plugin e aplica os escopos aprovados. A comunicação MCP
da tarefa tem contexto próprio. Veja [identidades e permissões](seguranca.md#identidades-e-o-que-cada-uma-alcança)
e [como os plugins se integram ao daemon](../guias/plugins.md).

## Veja também

- [Ciclo da tarefa](ciclo-da-tarefa.md)
- [Worktrees](worktrees.md)
- [Armazenamento](armazenamento.md)
- [Decisões de arquitetura](../contribuir/decisoes/README.md)
