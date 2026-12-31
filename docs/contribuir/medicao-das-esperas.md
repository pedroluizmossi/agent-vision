# Medição das esperas entre agents

Quanto tempo as tarefas ficaram paradas esperando um comando, o que isso atrasou e o que acontece quando se reproduz cada caso. É a
base da [decisão 0113](decisoes/0113-esperas-que-nao-prendem.md). Os números são de uma máquina só (Linux), com o banco de uso de uma
pessoa, lido em 2026-12-31, 19:43 UTC.

## De onde vêm os números

O banco foi copiado com a API de backup do SQLite, com a origem aberta em `mode=ro`, e só a cópia foi consultada. Ela tem 479 tarefas
(410 do Claude Code, 52 do Antigravity, 15 do Codex e 2 do Oh My Pi), das quais 221 são subtarefas, e 278 mil eventos de `events`.

Para cada tarefa, os eventos foram lidos na ordem:

- **Pausa:** começa num `result` com a última lista de `background_tasks` não vazia e termina no próximo sinal de atividade
  (`cli_turn`, `user_message`, `delivery`, `message`, `tool_call` do próprio agent) ou no `status` que assenta a tarefa. É o tempo em
  `running` com `waiting = background`, com o agent quieto.
- **Primeiro plano:** do `tool_call` ao `tool_result` de um comando, só os de 60 segundos ou mais. O agent está no meio do turno.
- **Tipo do comando:** por expressões regulares sobre o texto do comando. Com vários vivos na mesma pausa, ela conta uma vez, nesta
  ordem: servidor, programa aberto (o jogo do projeto), CI, `av wait`, timer, subagente, teste, build, `sleep`, outros.
- **Entrega atrasada:** as pausas da subtarefa entre a criação da linha em `task_deliveries` e o assentamento seguinte.

### Limites do dado

- O evento `background_tasks` só existe desde 2026-12-07. A janela de 30 dias tem, na prática, 24, e o uso cresceu no fim dela.
- Três pausas acabaram porque o daemon caiu ou a máquina desligou, e ficaram fora das somas. Duas delas pareceriam ter 9,9 horas: a
  máquina desligou 3 minutos depois de começarem.
- Uma pausa numa conversa do usuário não é, por si, prejuízo: o agent responde, e muitas vezes é o usuário testando o servidor.
- A classificação por texto erra em comandos compostos. Um comando de teste que também consulta o PR conta como CI, e cerca de 1,6 h das
  esperas por execução também citam um PR.
- No CI em primeiro plano, 13 chamadas (0,92 h) têm um `result` no meio: o turno acabou com o comando ainda aberto. E 0,26 h coincidem
  com uma pausa da mesma tarefa.
- O estado `waiting = background` dos scripts do Claude Code não vai para o log. Ali o comando aparece como primeiro plano.
- Codex e Oh My Pi têm uso pequeno demais para comparar: nenhuma pausa registrada.

## Quanto tempo as tarefas ficaram em pausa

| | 7 dias | 30 dias |
| --- | --- | --- |
| Pausas | 368 | 400 |
| Tarefas com pausa | 66 | 76 |
| Horas em pausa | 21,74 | 23,74 |
| Em conversas e tarefas raiz | 21,65 | 23,61 |
| Em subtarefas | 0,10 | 0,13 |
| Claude Code | 18,25 | 20,17 |
| Antigravity | 3,49 | 3,57 |

Da primeira resposta com um comando vivo até a tarefa assentar, nos 163 assentamentos de 30 dias: mediana de 5,1 minutos, p90 de 34,9
e máximo de 152,4. Esse intervalo inclui as respostas dadas no meio.

| O que segurava (30 dias) | Pausas | Horas |
| --- | --- | --- |
| CI | 157 | 10,37 |
| Servidor | 70 | 9,15 |
| Programa aberto (o jogo do projeto) | 30 | 1,61 |
| Teste | 92 | 0,96 |
| Subagente da CLI | 17 | 0,88 |
| `av wait` | 3 | 0,25 |
| Build | 10 | 0,17 |
| Outros | 16 | 0,15 |
| Timer do Antigravity | 3 | 0,12 |
| `sleep` ou laço | 2 | 0,10 |

| Como a pausa acabou (30 dias) | Pausas | Horas |
| --- | --- | --- |
| O comando acabou e a CLI voltou a falar | 222 | 13,43 |
| O usuário mandou uma mensagem | 153 | 5,95 |
| A tarefa assentou sem outra resposta | 17 | 4,27 |
| Outros | 8 | 0,09 |

A terceira linha é a única em que **a resposta final já estava dada e só faltava o comando**. Das 4,27 horas, 3,90 foram de servidores.
Quando a CLI voltou a falar depois do CI, usou ferramentas em 74 de 80 vezes: quase sempre havia trabalho a continuar.

O prazo de `AV_LIVE_BACKGROUND_SECS` (2 h 30 min) venceu **2 vezes**, as duas com um daemon de teste.

### Os cinco piores casos

| Tarefa | CLI | Em pausa | Da 1ª resposta ao fim | O que segurava |
| --- | --- | --- | --- | --- |
| `2b271143` | Antigravity | 129 min | 152 min (venceu o prazo) | `av daemon` de teste |
| `af4fba2b` | Claude Code | 104 min | 112 min | servidor de desenvolvimento do app |
| `82d10333` | Claude Code | 94 min | 119 min | `vite` e `av daemon` de teste |
| `82d10333` | Claude Code | 85 min | 150 min (venceu o prazo) | `vite` e `av daemon` de teste |
| `d47b0ddf` | Claude Code | 44 min | 46 min | o jogo do projeto, aberto |

## O que atrasou para quem delegou

Das 264 entregas, **8 tiveram pausa na subtarefa e puderam ser medidas, com 7,5 minutos ao todo**. As oito são do Antigravity, que solta em
segundo plano todo comando de mais de 10 segundos; uma foi cancelada. A nona, `11a13062`, do Claude Code, é uma das três que a queda
cortou.

O que a subtarefa tinha dito antes da pausa e o que disse depois, em caracteres:

| Subtarefa | Antes da pausa | Maior mensagem depois |
| --- | --- | --- |
| `fd5594d9` | 221 | 12.260 |
| `d2687de1` | 80 | 10.330 |
| `5c8b47d1` | 116 | 8.899 |
| `2239efa0` | 121 | 12.739 |
| `210d2e4e` | 154 | 17.431 |
| `aebc8228` | 101 | 11.096 |
| `b4bd7dde` | 99 | 9.303 |
| `515f95d1` (cancelada) | 294 | nada |
| `11a13062` (interrompida) | 1.957 | 410 |

Nas sete que terminaram, a primeira resposta era só "estou rodando os testes".

O tempo das subtarefas vai para o primeiro plano. Em 30 dias, comandos de 60 segundos ou mais: testes 27,9 h, outros 5,4 h, build 4,1 h,
`sleep` ou laço 1,8 h, servidor ou programa 0,4 h e **CI 0,1 h**. Os mais longos foram testes de 30 minutos, o prazo que o próprio agent pediu.

## CI: antes e depois de o `watch` aceitar PR

O `watch` de PR saiu na 0.44.0, que esta máquina passou a usar em 2026-12-31, 08:05 UTC.

| Espera por CI | Antes (29,5 dias) | Depois (11,6 horas) |
| --- | --- | --- |
| Segundo plano, checks de PR | 4,71 h | 0 |
| Segundo plano, execução ou branch | 5,07 h | 0 |
| Segundo plano, não identificado | 0,58 h | 0 |
| Primeiro plano, checks de PR | 5,73 h | 0,02 h |
| Primeiro plano, execução ou branch | 2,62 h | 0,20 h |
| **Total** | **18,72 h** | **0,22 h** |
| **A cada 100 respostas** | **0,78 h** | **0,19 h** |

As duas colunas têm tamanhos muito diferentes: compare só a última linha. São 2.414 respostas antes e 116 depois. Nesse meio dia, 15 esperas de PR
foram entregues, somando 4,1 h em que nenhuma sessão ficou presa. A amostra é pequena, e outras mudanças entraram juntas: indica
a direção, não prova o tamanho.

O que o `watch` ainda não cobre é a execução avulsa (`gh run watch` da `master`, de uma branch ou de uma release): até 7,7 h das 18,7 h.

## Prazo menor: quanto cortaria

Horas de pausa além do prazo, contado da primeira resposta com um comando vivo:

| Prazo | Total | Servidor | CI |
| --- | --- | --- | --- |
| 10 min | 13,61 | 7,91 | 4,36 |
| 20 min | 9,94 | 6,91 | 2,41 |
| 30 min | 7,46 | 6,16 | 1,00 |
| 60 min | 4,32 | 4,29 | 0,00 |

Se cada mensagem do usuário renovasse o prazo, 30 minutos cortariam 3,38 h de servidor. Das 70 pausas de servidor, 49 acabaram com o
usuário mandando uma mensagem (3,25 das 9,15 h): um prazo curto derrubaria parte dos servidores em uso.

## Reprodução

Os resultados são de antes da fase 1 da decisão 0113, que corrigiu o aviso do `watch` retido, a resposta perdida na queda e o `wait`
que não dizia o que faltava. O comando que renova outro continua como está na tabela.

O daemon da `master` (`e9f86a33`) rodou com banco, pasta pessoal e porta próprios, com uma CLI falsa em Python no papel da sessão viva do
Claude Code. Ela responde, deixa um comando vivo e abre um turno quando ele acaba, como a CLI real
([0028](decisoes/0028-sessao-viva-do-claude-code.md)). Os estados foram lidos do banco a cada 0,25 s. Tempos em segundos desde o começo.

| Caso | O que aconteceu |
| --- | --- |
| Subtarefa responde e deixa um comando de 120 s | respondeu em 0,4 s; ficou `running` até 120,6; entregue em 120,6, já com a segunda resposta |
| Subtarefa deixa um servidor | respondeu em 0,4 s; ainda `running` em 170; **Parar** o comando assentou e entregou em 170,3 |
| O mesmo servidor, com o prazo em 40 s | respondeu em 0,5 s; encerrado, assentado e entregue em 40,4 |
| Pai com duas, e só uma segura | a rápida foi entregue em 1,7 s, sem esperar a outra; a segunda em 120,6 |
| Pai com `wait` de 60 s | voltou em 61,5 s com `status: "running"` e o texto da primeira resposta em `summary`, sem dizer que só falta um comando |
| Três níveis, com um servidor na neta | avó e mãe em `waiting` até o fim da medição (185 s) |
| `watch` num alvo com um comando | o alvo assentou, e o aviso saiu no mesmo quarto de segundo (120,6) |
| `watch` num chat com um servidor | a espera seguiu aberta até o fim da medição (185 s) |
| **`watch` feito por quem deixou um servidor** | o alvo parou em 15,4 s, o aviso ficou `ready` e **não saiu** até o fim (75 s); com o prazo em 30 s, saiu em 32,3, quando o servidor foi encerrado |
| **Comando que renova outro** (20 s, cinco vezes, prazo de 30 s) | durou 100,4 s: o prazo recomeça a cada lista vazia |
| **Queda do daemon com a subtarefa em pausa** | o pai recebeu `failed` com "interrompida: o daemon foi reiniciado"; a resposta pronta sumiu do resumo |

No último caso, o pai esperava parado. Se ele também estivesse rodando, viraria `failed` e a entrega ficaria retida (`parent_failed`) até
um turno dele acabar bem. Foi o que aconteceu com a `11a13062`, a única subtarefa do histórico que caiu em pausa.

O prazo que recomeça não chegou a prender ninguém no histórico: a retomada mais longa ficou a 45 minutos da primeira pausa.

A CLI falsa obedece às palavras da mensagem, e o aviso do `watch` cita o título do alvo. Por isso, dois vigias repetiram o comando do
alvo depois de avisados. Isso não muda os horários acima. Não foi testado com CLIs reais nem no Windows.

Um segundo agent refez as contas com código próprio e tentou derrubar as conclusões. Os totais se confirmaram; as pausas de subagente, a
classificação do CI e a do jogo foram corrigidas aqui por causa dele.
