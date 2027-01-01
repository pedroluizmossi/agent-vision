---
id: orquestracao
title: Orquestração entre agents
title_en: Agent orchestration
category: advanced
order: 10
icon: Network
keywords: [subtarefas, delegação, delegation]
---

# Orquestração entre agents

Uma tarefa pode passar partes do trabalho a outros agents. Cada parte vira uma **subtarefa**, com a própria conversa, e o
resultado volta para a tarefa que a criou, chamada aqui de **pai**. Você só precisa pedir: quem chama as ferramentas é o agent.

- **Vai usar pela primeira vez?** Comece pelo [caminho principal](#caminho-principal).
- **Quer saber se os arquivos se misturam?** Veja [onde a subtarefa trabalha](#onde-a-subtarefa-trabalha).
- **Procura um parâmetro?** A referência completa das ferramentas está em [MCP](../referencia/mcp.md).

## Caminho principal

Antes de começar, confira:

- a tarefa pai está com autonomia **Total** (`full`). Em **Somente leitura**, ela [não recebe as ferramentas](#quem-recebe-as-ferramentas);
- a CLI de cada agent está instalada e com login (`av agents` mostra as instaladas);
- para isolar as edições, a pasta é um repositório Git com pelo menos um commit. Faça commit do que a subtarefa precisa ver.

Abra um [chat](app/chat.md) ou uma [tarefa](app/delegar.md) no projeto e diga o que delegar, para quem e quando parar. Por exemplo:

```text
Delegue ao Implementador: documente no README um comando de instalação que já existe no projeto,
sem mudar outros arquivos. Quando ele terminar, peça ao Revisor para conferir o diff.
Mostre o parecer e espere a minha confirmação antes de mesclar.
```

**Implementador** e **Revisor** são [presets padrão](presets-e-modelos.md#presets-padrão). Se você os renomeou ou apagou, use os nomes que
aparecem em **Bots → Agents**. Para não escolher quem faz cada parte, use o modo [**Coordenado**](app/delegar.md#modos).

Neste exemplo, o agent pai pede uma worktree explicitamente para que o Revisor possa conferir a entrega antes da integração.

| Passo | Chamada | O que volta |
| --- | --- | --- |
| 1. Ver quem está disponível | `list_agents {}` | os presets liberados e os agents instalados |
| 2. Delegar | `delegate {"preset": "Implementador", "isolated": true, "prompt": "..."}` | o id da subtarefa, na hora |
| 3. Aguardar | encerra o turno, ou `wait {"ids": ["<id>"]}` | o [resultado chega sozinho](#o-resultado-chega-sozinho); o `wait` serve para esperar dentro do turno |
| 4. Conferir | `result {"id": "<id>", "diff": true}` | a resposta final e o diff |
| 5. Revisar | `delegate {"preset": "Revisor", "review": "<id>", "prompt": "..."}` | outra subtarefa, na worktree da primeira, que devolve o parecer |
| 6. Corrigir, se preciso | `send {"id": "<id>", "message": "..."}` | a subtarefa continua a mesma conversa |
| 7. Integrar ou jogar fora | `merge {"id": "<id>"}` ou `discard {"id": "<id>"}` | o trabalho entra na pasta do pai, ou a worktree e a branch são apagadas |

**O que você vê:** as subtarefas aparecem na tela do pai, com o custo somado, e a [aba Comunicação](app/comunicacao.md) mostra cada pedido e
resposta. Enquanto o pai espera, o estado dele é **Aguardando subtarefas**.

**Como conferir:** antes de confirmar, leia o diff e veja quais comandos o Revisor rodou. Depois do `merge`, confira a mudança na pasta do
pai. Se o pai também estiver numa worktree, ela só chega ao projeto quando você [mesclar o pai](app/tarefa.md#revisar-mudanças).

### Escrever o pedido da subtarefa

A subtarefa **não recebe a conversa do pai**. O `prompt` precisa dizer o objetivo, os arquivos, o que não mudar e como conferir:

```text
Objetivo: documentar no README um comando de instalação que já existe no projeto.
Arquivos: altere só README.md. Procure o comando nos scripts e manifestos.
Não faça: não crie comandos e não mude a configuração.
Confira: o comando citado existe no projeto.
Entregue: o que mudou, onde você achou o comando e o que não deu para conferir.
```

Delegue partes que possam andar separadas. Se duas mudam os mesmos arquivos, a segunda a entrar pode ter conflito no `merge`: faça uma
depois da outra.

## Onde a subtarefa trabalha

Sem `isolated` no pedido, vale esta tabela:

| Subtarefa | Onde roda | Vê o que o pai não commitou? | Como o trabalho volta |
| --- | --- | --- | --- |
| `read-only` | na pasta do pai | sim | só a resposta |
| `full`, com preset **sem** worktree | na pasta do pai | sim | as edições já estão na pasta |
| `full`, com preset **com** worktree ou sem preset, num repositório Git | numa worktree própria | não: parte do último commit | `merge` ou `discard` |
| a mesma, quando não dá para criar a worktree (fora do Git, por exemplo) | na pasta do pai | sim | as edições já estão na pasta |
| com `review` | na worktree da subtarefa revisada | só o que está naquela worktree | o parecer |

`isolated: true` exige a worktree: se ela não puder ser criada, o `delegate` é recusado. `isolated: false` roda na pasta do pai.
Com `review`, o `isolated` não muda nada.

Duas subtarefas que editam na pasta do pai ao mesmo tempo podem sobrescrever uma à outra. Para trabalho em paralelo, prefira worktrees.
A pasta do pai é a worktree dele, se ele estiver numa. As regras completas estão em [Worktrees](../conceitos/worktrees.md#subtarefas).

### Quando algo é recusado

| O que aconteceu | O que fazer |
| --- | --- |
| O agent diz que não tem as ferramentas | confira a autonomia, **Pode delegar para** no preset e o [limite de níveis](#limites-por-árvore) |
| A subtarefa não viu uma mudança do pai | faça commit antes de delegar, ou peça `isolated: false` |
| O `merge` recusou por mudanças locais | faça commit ou guarde as mudanças do pai nos mesmos arquivos e tente de novo |
| O `merge` recusou porque um revisor ainda roda | espere o parecer, ou cancele a revisão |
| A subtarefa terminou com uma pergunta | responda com `send`; o trabalho [ainda não acabou](#perguntas-e-avisos-da-subtarefa) |
| A subtarefa ficou na fila | o [limite de subtarefas ao mesmo tempo](#limites-por-árvore) foi atingido; ela abre sozinha |

## Ferramentas

Resumo; os parâmetros e os padrões de cada uma estão em [MCP](../referencia/mcp.md).

| Ferramenta    | O que faz                                                                  |
| ------------- | -------------------------------------------------------------------------- |
| `list_agents` | lista os presets liberados para a tarefa, os [níveis de modelo](niveis-de-modelo.md) e os agents instalados |
| `delegate`    | cria uma subtarefa, por preset, por nível de modelo ou por agent, e devolve o id na hora; com `review`, ela roda na worktree de outra subtarefa parada e recebe `changes`, que devolve o diff |
| `wait`        | espera a primeira subtarefa terminar; devolve as que terminaram e ainda não foram vistas, as pendentes e os avisos (`notes`) |
| `result`      | devolve a resposta final da subtarefa e, se isolada, a lista dos arquivos que mudaram; com `diff`, também o diff |
| `send`        | manda uma nova instrução para uma subtarefa, parada ou [rodando](#mudar-o-rumo-de-uma-subtarefa); é também como se responde a uma pergunta dela |
| `cancel`      | cancela uma subtarefa em execução (e as que ela delegou)                    |
| `merge`       | leva o trabalho de uma subtarefa isolada para a pasta de quem delegou       |
| `discard`     | apaga a worktree e a branch de uma subtarefa isolada                        |

As ferramentas aceitam o id da subtarefa ou o começo dele. Se o tempo do `wait` acabar antes, ele devolve
o estado do momento; o agent chama de novo para continuar esperando.

Uma subtarefa pode já ter respondido e seguir `running` só porque deixou um comando em segundo plano. O `wait` e o `result` dizem isso
em `only_waits`: quais comandos, há quantos segundos, e que a resposta ainda pode mudar. O resultado só é entregue quando o comando
acaba ([ADR 0113](../contribuir/decisoes/0113-esperas-que-nao-prendem.md)). Por isso a subtarefa é orientada a não vigiar o CI nem deixar
um servidor ligado, e a terminar dizendo o que falta conferir.

## O resultado chega sozinho

O resultado de toda subtarefa criada ou retomada por `delegate` e `send` chega a quem a invocou assim que ela
termina. O pai pode encerrar o turno em vez de esperar: ele fica em `waiting`, e o agent-vision abre um turno
novo nele, pela mesma sessão, com uma mensagem que traz, de cada uma, o id, o id da entrega, a função, o estado,
a branch da worktree e a resposta, inteira até 6.000 caracteres (com mais de quatro juntas, elas dividem 24.000). A que foi cortada
diz isso, e o resto sai pelo `result`. A mensagem começa com "[Aviso do agent-vision, não é uma mensagem
do usuário]".

- Cada resultado vem assim que fica pronto, sem esperar os das irmãs. Com o pai trabalhando, entra
  [no meio do turno dele](#avisos-e-achados-no-meio-do-trabalho).
- O que o pai já leu com `wait` ou `result` não volta.
- Uma subtarefa que delegou e espera as dela ainda não terminou.
- O turno aberto pela entrega é um turno comum: conta no custo. O que não
  dá para entregar fica retido, com o motivo, e o pai passa a `blocked`.

Os estados, as retidas e o que acontece num cancelamento ou reinício estão em
[Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md#entregas-de-subtarefas).

## Perguntas e avisos da subtarefa

Toda subtarefa sabe, pelo prompt de sistema, que a resposta final vai para quem a delegou
([ADR 0026](../contribuir/decisoes/0026-subtarefa-pergunta-e-avisa-quem-delegou.md)). A revisão (a automática ou
a pedida por `review`) fica de fora: ela não pergunta nem avisa, só devolve o parecer e, na pedida, os
[achados](#avisos-e-achados-no-meio-do-trabalho).

- **Pergunta:** diante de uma dúvida que bloqueia, ela encerra o turno com a pergunta, começando por
  "Pergunta:". A pergunta chega ao pai como qualquer resultado, e ele responde com `send`; a subtarefa continua a
  mesma conversa. O daemon reconhece a pergunta: a entrega avisa o pai que o trabalho não acabou, a revisão
  automática não abre e o item planejado fica esperando. No app, o cartão ganha o selo "fez uma pergunta", e o
  detalhe da tarefa mostra a pergunta.
- **Aviso:** para avisar sem parar (uma mudança que afeta o pai, um problema fora do escopo), ela chama
  `notify_parent`, que chega a quem já recebe o MCP do daemon (a tarefa só leitura não o liga só por isso). O
  aviso não abre turno num pai parado: espera o próximo resultado. Com `urgent`, faz o `wait` em andamento voltar
  na hora (um a cada 5 minutos por subtarefa). No máximo
  5 avisos sem ler por subtarefa, até 2.000 caracteres cada. Os avisos aparecem na aba Comunicação das duas
  tarefas, com a hora e se o pai já viu.

### Avisos e achados no meio do trabalho

Uma subtarefa que revisa ou procura problemas não precisa terminar para o pai começar a corrigir. Assim que confirma um
problema, ela o manda com `report_finding`: a gravidade, o que acontece, o arquivo, a linha e o conserto sugerido
([ADR 0093](../contribuir/decisoes/0093-avisos-no-meio-do-turno.md)). A resposta final continua completa.

Quando o pai vê um aviso, um achado ou um resultado depende do que ele está fazendo:

| O pai está | Aviso | Achado | Resultado |
| --- | --- | --- | --- |
| trabalhando, na [sessão viva](../conceitos/ciclo-da-tarefa.md#sessão-viva) | entra no turno, entre duas etapas | entra no turno | entra no turno |
| trabalhando, sem a sessão viva | no próximo `wait` ou turno | no próximo `wait`; o grave abre um turno no fim deste | no fim do turno |
| num `wait` | na resposta dele; o `urgent` o faz voltar | o grave e o médio fazem o `wait` voltar | faz o `wait` voltar |
| parado, à espera da subtarefa | com o próximo resultado | o grave abre um turno; os outros vão com o próximo | abre um turno |

- **Nada é interrompido.** Um comando em primeiro plano termina antes de o pai ler. Na conversa, uma linha mostra o que chegou e
  de quem, e não uma mensagem sua.
- **Custo:** o que entra no turno não abre outro. O achado grave que acorda um pai parado abre um turno pago. O agent-vision espera
  15 segundos para juntar os que chegarem próximos, e cada subtarefa abre no máximo 3 turnos assim. Mude em **Configurações →
  Sistema → Turnos abertos por achados** ou em `AV_MAX_FINDING_WAKES` (com 0, nenhum).
- **Corrigir com a revisão em andamento:** o pai manda o conserto com `send` à subtarefa revisada. Se um arquivo muda depois que o
  revisor o leu, o `finish_review` devolve a ficha com a lista do que mudou, para ele conferir só aquilo. Isso acontece até duas
  vezes por turno. Depois, a ficha vale e diz que a worktree ainda mudava.
- **Quem manda achados:** toda subtarefa que já recebe o MCP do daemon e a revisão pedida com `review`. A revisão automática não:
  ninguém espera por ela, e o veredito volta sozinho. São até 30 achados por subtarefa.
- **Num plano coordenado**, os avisos e achados entram no turno da coordenadora, e os resultados esperam o fim dele, com a
  supervisão.

### Mudar o rumo de uma subtarefa

O pai pode mandar `send` a uma subtarefa que está rodando, para corrigir o pedido ou contar algo que mudou, sem cancelar
([ADR 0094](../contribuir/decisoes/0094-pai-e-irmas-no-meio-do-turno.md)). A instrução entra no turno dela entre duas etapas, e o
resultado é um só. Se o turno acabar antes, ou se ela roda sem a sessão viva, a instrução abre o turno seguinte, e só o resultado
dele conta como final. A resposta da ferramenta diz qual dos dois casos é.

- Na conversa da subtarefa, a mensagem aparece com "Enviada pela tarefa que delegou esta". Antes de ser lida, fica na fila, onde
  você pode editá-la ou tirá-la.
- Se a subtarefa falhar ou for cancelada antes, a instrução é descartada: o pai recebe o fim e decide.
- Uma sessão do terminal continua mandando `send` só a uma tarefa parada.

### Entre subtarefas

Uma subtarefa que muda algo de que outra depende, como uma API ou um formato, pode avisá-la direto. `list_siblings` mostra as outras
subtarefas da mesma tarefa, e `notify_sibling` manda o aviso.

- **É um aviso, não uma ordem.** Chega no meio do turno, marcado como dado de outra subtarefa. Quem divide o trabalho e decide
  continua sendo o pai.
- **Nunca abre um turno.** Se a outra terminar sem ler, o aviso vai para o pai, que pode repassar.
- **Limites:** até 2.000 caracteres, 5 sem ler por destino e 20 por subtarefa. Não alcança revisões nem subtarefas de outra tarefa.
- Você vê esses avisos na aba **Comunicação**. Para desligar, defina `AV_SIBLING_NOTES=0` no daemon.

Na aba **Comunicação** de uma árvore de tarefas, cada troca vira uma mensagem marcada: a instrução de cada
`delegate` ou `send`, o relatório do fim de cada turno invocado (marcado como pergunta quando for o caso, e lido
quando o pai o viu pelo `wait`, pelo `result`, no meio do turno ou por um turno de entrega), cada aviso e cada achado.

## Esperar algo que não foi delegado

Uma conversa também pode ser chamada de volta quando uma tarefa ou um chat que ela **não** delegou parar, ou quando uma execução de
[workflow](app/workflows.md) acabar. Peça, por exemplo,
"instale o beta quando a tarefa do pacote terminar": o agent chama `watch` com o id, encerra o turno, e o agent-vision abre outro
quando acontecer ([ADR 0079](../contribuir/decisoes/0079-esperas-por-tarefas-de-fora.md)).

| Ferramenta     | O que faz                                                                  |
| -------------- | -------------------------------------------------------------------------- |
| `watch`        | registra a espera por um id (tarefa, chat ou execução de workflow) ou pelo endereço de um pull request, com `timeout_minutes` opcional (padrão de um dia, no máximo sete) |
| `watch_list`   | mostra as esperas abertas e as tarefas, os chats e as execuções de workflow em andamento que dá para acompanhar |
| `watch_cancel` | retira uma espera                                                          |

- **Quando avisa:** o alvo terminou, falhou, foi cancelado, foi apagado ou parou numa pergunta, ou o prazo acabou. O aviso diz qual
  alvo e o que houve, com o começo da resposta final marcado como dado. A pergunta que o alvo registra e segue trabalhando só
  avisa no fim do turno dele.
- **Só quando o alvo para de verdade.** Com uma mensagem na fila dele, o aviso espera o turno que ela abre. Se ele falha e é
  reenviado sozinho, a espera passa para a tentativa nova.
- **Uma vez por pedido.** Se o alvo já tinha parado, a resposta da ferramenta traz o resultado na hora, sem outro turno.
  Só há repetição se a CLI ou o daemon cair antes de o turno abrir: o aviso sai de novo, com o mesmo id.
- **O que dá para acompanhar:** as tarefas e os chats do mesmo projeto, dos projetos do [espaço de
  trabalho](app/README.md#conversa-no-espaço) cujas pastas a conversa recebeu e da própria árvore. A conversa do
  [assistente](app/assistente.md) acompanha qualquer projeto. Um id fora disso é recusado como um que não existe.
- **Pull requests:** com o endereço de um PR, `watch` espera os checks (o CI) dele. Avisa quando todos terminam, na primeira falha
  (com o nome e o endereço do check) ou se o PR for fechado sem merge. O agent-vision consulta o provedor ligado a cada 20 segundos, só enquanto há
  uma espera aberta. Sem nenhum check, o PR só conta como terminado 3 minutos depois de o último commit aparecer. Um envio durante a espera
  recomeça esse prazo, porque o commit novo ainda não tem checks.
- **Workflows:** com o id de uma execução, `watch` avisa quando ela acaba: como terminou cada passo, por que parou e a última saída. A
  confirmação que ela pede a você não acorda a conversa. O [assistente](app/assistente.md#serviços-workflows-e-agendamentos) espera sozinho
  pelo workflow que ele roda ([ADR 0107](../contribuir/decisoes/0107-ci-e-workflow-tambem-acordam.md)).
- **Serviços:** a queda de um serviço se espera com [`service_watch`](servicos.md#aviso-de-queda), com as mesmas regras.
- **Quem pode esperar:** a conversa que fala com você. Subtarefas, revisões e passos de workflow não recebem as ferramentas,
  porque o resultado deles já saiu no fim do turno.
- **A conversa continua concluída** enquanto espera. O quadro **Esperando outra conversa**, na conversa, mostra cada espera com o
  prazo, e o **×** para de esperar. Cancelar ou encerrar a conversa, ou parar tudo, também retira as esperas.
- **A sua mensagem vem antes.** Com um turno aberto, uma mensagem na fila, o projeto pausado, a conversa em falha ou uma
  pergunta dela sem a sua resposta, o aviso espera. Os que ficarem prontos juntos chegam numa mensagem só.
- **Com um comando em segundo plano**, a conversa que já respondeu é avisada na hora, no mesmo turno, e o comando continua
  ([ADR 0113](../contribuir/decisoes/0113-esperas-que-nao-prendem.md)).
- **Reinício do daemon:** as esperas continuam, e o que aconteceu com ele parado é avisado na volta.
- **Custo:** cada aviso abre um turno ou, com um comando em segundo plano, uma resposta. Cada conversa tem até 5 esperas abertas, que mudam em **Configurações → Sistema** ou em
  `AV_MAX_WATCHES` (com 0, as ferramentas saem). Duas conversas não esperam uma pela outra, e depois de 10 avisos
  seguidos a conversa só espera de novo quando você mandar uma mensagem.

## Quem recebe as ferramentas

Toda tarefa com autonomia `full` recebe as ferramentas de delegação. Ficam de fora:

- quem roda em `read-only` não recebe (a subtarefa também só leria);
- uma [orquestração direta](app/assistente.md#orquestração-direta) sem plano aprovado não recebe, e nenhum outro caminho
  abre subtarefa nela. Ela tem só `plan_propose`, `plan_proposal` e `plan_revise`; aprovado o plano, troca essas três pelas de
  delegação;
- quem revisa uma worktree não recebe (só devolve o parecer);
- uma tarefa de preset com **Pode delegar para** vazio não recebe (ver
  [Presets](presets-e-modelos.md#como-funciona));
- uma subtarefa que já está no último nível permitido (`AV_MAX_DEPTH`) não recebe.

Uma tarefa que só tem um plugin liberado no preset, como o [ai-memory](integracoes/ai-memory.md), recebe o mesmo endpoint
MCP, mas só com as ferramentas dele; o daemon confere de novo no `tools/call`, então chamar uma
ferramenta de delegação pelo nome também é recusado. O mesmo vale para as
[conexões e skills](conexoes.md) da tarefa: as ferramentas das conexões (`<conexão>__<ferramenta>`) e as
das skills (`skill_get`, `skill_file`) chegam pelo mesmo endpoint, e o `tools/call` só atende nome que está
no catálogo daquela tarefa.

## Itens de trabalho do projeto

O MCP de um turno pode consultar o backlog do seu projeto com `list_work_items` (páginas de até 25)
e `get_work_item` (`id`). A execução atribuída a uma tarefa planejada também pode usar
`update_work_item` (`note`, `waiting?`) para informar progresso ou pedir informação e
`finish_work_item` (`evidence`, uma entrada por critério) para declarar a entrega pronta. Numa tarefa que
pede [diagnóstico antes do conserto](app/backlog.md#diagnosticar-antes-de-consertar), ela recebe também
`diagnose_work_item` (`diagnosis`) enquanto o diagnóstico não foi registrado. A declaração
só produz uma transição se o turno acabar com sucesso e a atribuição continuar válida. Ela não concede
permissão para administrar outros itens ou alterar o provedor remoto. A execução que coordena uma feature ou
um épico delega as tarefas dele com `delegate` e `work_item`, e cada subtarefa passa a responder pela sua
tarefa (ver [Executar uma feature](app/backlog.md#executar-uma-feature)). A tarefa aberta no terminal recebe
as mesmas ferramentas ([Terminal de uma tarefa](app/terminais.md#terminal-de-uma-tarefa)). No Oh My Pi, consulte `av_tools`
e invoque essas ferramentas por `av_call`. Ver [planejamento](../contribuir/decisoes/0016-planejamento-e-execucao-de-tarefas.md).

## Como cada CLI recebe

O servidor MCP fica no próprio daemon, em `http://127.0.0.1:7317/mcp/{id da tarefa}` (Streamable HTTP,
sem sessão, só JSON-RPC por POST). O id no caminho identifica quem chama.

| CLI         | Como recebe                                                                                     |
| ----------- | ----------------------------------------------------------------------------------------------- |
| Claude Code | servidor MCP `agent_vision` por `--mcp-config`, liberado com `--allowedTools mcp__agent_vision` e com `timeout` de 600 s, para o `wait` não cair no limite padrão de ~60 s |
| Codex       | servidor MCP `agent_vision` por `-c mcp_servers.agent_vision.*`, com aprovação automática (`default_tools_approval_mode="approve"`) e `tool_timeout_sec=600`, para o `wait` não cair no limite padrão de 60 s |
| Oh My Pi    | extensão gerada pelo daemon (`--extension`, arquivo `agent-vision-omp.ts`), com as ferramentas prefixadas por `av_` (só quando a tarefa pode delegar, `AV_MCP_DELEGATE=1`), mais `av_tools` e `av_call` para o resto do catálogo, e o endpoint em `AV_MCP_URL`; o Oh My Pi não aceita servidor MCP por execução |

As tarefas rodam sem terminal, então ninguém aprovaria uma chamada: por isso as ferramentas já saem
liberadas em cada CLI.

O desenho abaixo resume a sequência. A versão inteira, com links para o código, está no
[diagrama de delegação](../diagramas/delegacao-entre-agents.html) (abra no navegador a partir de um clone).

```mermaid
sequenceDiagram
    participant P as Tarefa pai (CLI)
    participant D as Daemon (MCP /mcp/{pai})
    participant S as Subtarefa (CLI)
    P->>D: tools/call delegate {preset, prompt}
    D->>D: confere limites, autonomia e presets liberados
    D->>S: com vaga, inicia a CLI na pasta do pai (ou numa worktree)
    D-->>P: id da subtarefa
    P->>D: tools/call wait {ids}
    S-->>D: eventos e resultado
    D-->>P: estado de cada subtarefa
    P->>D: tools/call result {id}
    D-->>P: resposta final e diff
    P->>D: tools/call merge {id}
    D-->>P: trabalho trazido para a pasta do pai
```

## Regras

- **Só uma tarefa em execução delega.**
- **A subtarefa roda na pasta de quem delegou** (a worktree do pai, se ele estiver numa) e **nunca com
  autonomia maior** que a dele. Sem `autonomy`, vale a do preset ou a do pai, sempre limitada pela do pai.
- **Worktree:** quem edita num repositório Git fica isolado por padrão, menos com um preset que não pede worktree (ver
  [Onde a subtarefa trabalha](#onde-a-subtarefa-trabalha)). O `merge` recusa se a pasta do pai tiver mudanças locais nos arquivos que a
  subtarefa alterou.
- **Mesclar ou descartar espera o revisor:** enquanto uma revisão da subtarefa (a automática ou a pedida com
  `review`) está na fila ou rodando na worktree dela, `merge` e `discard` são recusados. Com a revisão terminada,
  os dois fecham a sessão do revisor. O `review` também serve para testar o que ainda não foi mesclado: é assim que o
  [Tech lead](presets-e-modelos.md#presets-padrão) manda o Testador usar a mudança dentro da worktree dela.
- **Um agent só enxerga e controla as subtarefas que ele mesmo delegou.**
- **Presets:** uma tarefa com **Pode delegar para** só delega para esses presets; sem preset, ela delega a
  qualquer preset ou agent. Com `preset` e um `agent` diferente do dele, o modelo e o esforço do preset ficam de
  fora (são do agent do preset); o resto do preset vale, e o que o pedido traz sempre vale. O terminal faz o mesmo.
- A subtarefa herda a origem do pai (issue ou work item). Uma subtarefa do Claude Code de um pai do Claude
  Code usa a mesma conta, também quando há uma tarefa de outra CLI entre as duas.
- **Cancelar uma tarefa cancela as subtarefas dela.** Apagar uma tarefa apaga as subtarefas junto, e é
  recusado enquanto alguma ainda roda ou enquanto um revisor (`review`) estiver na fila ou rodando na worktree
  dela.
- `result` devolve até 12.000 caracteres de resumo e até 16.000 caracteres de diff.

## Limites por árvore

Os limites valem por árvore (a tarefa do usuário e tudo o que saiu dela). Passar do de subtarefas rodando não é
erro: a subtarefa entra na [fila](../conceitos/ciclo-da-tarefa.md#fila-de-subtarefas), e o agent pode delegar
tudo de uma vez. Nos outros, o `delegate` é recusado com uma mensagem para o agent. O de subtarefas criadas
segura um laço de delegação, não a vida da árvore: conta só as criadas dentro da janela, então uma conversa ou
uma sessão do terminal de vários dias volta a delegar conforme as mais antigas saem dela.

| Limite                         | Padrão   | Variável           |
| ------------------------------ | -------- | ------------------ |
| níveis de subtarefas           | 2        | `AV_MAX_DEPTH`     |
| subtarefas rodando ao mesmo tempo | 10 | `AV_MAX_SUBTASKS` |
| subtarefas criadas nas últimas 24 h | 50 | `AV_MAX_TREE_TASKS` (janela em `AV_TREE_TASKS_WINDOW_HOURS`) |

Para mudar os três, abra **Configurações → Sistema → Orquestração e fila** ou defina a variável, que
[vale mais que o app](../referencia/ambiente.md#limites-de-subtarefas). A mudança no app vale na hora:

- **Mais subtarefas ao mesmo tempo:** as que esperam na fila abrem até o novo limite.
- **Menos subtarefas ao mesmo tempo:** as que rodam continuam, e as da fila só abrem quando couber.
- **Níveis e subtarefas criadas:** valem na próxima delegação. Uma tarefa com a
  [sessão viva](../conceitos/ciclo-da-tarefa.md#sessão-viva) aberta pode guardar a lista de ferramentas que leu ao abrir.
  Com menos níveis, a chamada que ela fizer é recusada. Com mais, ela pode só ver as ferramentas de delegação quando o
  processo reabrir (por exemplo, depois de ficar ocioso).

Uma [prévia de plano](app/assistente.md#rever-a-proposta) mostra quantas subtarefas rodam ao mesmo tempo. Se esse limite
mudar antes de você aprovar, a aprovação falha e diz o que mudou: peça uma nova prévia.

Ver [Ambiente](../referencia/ambiente.md) e [Custos e limites](../conceitos/custos-e-limites.md).

## Onde acompanhar

No app, a tela da tarefa lista as subtarefas e o custo somado. Em `av ps`, as subtarefas aparecem com `↳`.
