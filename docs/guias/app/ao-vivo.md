---
id: ao-vivo
title: Ao vivo
title_en: Live
category: monitoring
order: 10
icon: Radio
routes: ["/live"]
---

# Mural ao vivo

O **Mural ao vivo** (`#/live`, **Ao vivo** no cabeçalho) mostra, lado a lado, o que está rodando agora:
tarefas, sessões locais das CLIs e serviços, com a saída atualizada pelo WebSocket. Acima deles, uma faixa
mostra os jobs em segundo plano (resumos, panoramas e as outras operações da [Atividade](atividade.md)),
que dá para desligar em **Configurações → Monitoramento**.

## Visualização e filtros

Em **Grade**, as tarefas e sessões fixadas vêm primeiro, seguidas pelos alertas e pelas execuções.
As esperas e sessões encerradas aparecem compactas em **Todos**. A ordem dentro de cada grupo se
mantém enquanto chegam mensagens. O alfinete fixa a tarefa ou sessão enquanto você estiver no mural.

- **Lista** reduz os cartões a linhas compactas. O app guarda a preferência entre Lista e Grade em
  `av.live.view`. Para abrir o histórico de um cartão, use o botão de [foco](#foco-e-faixas).
- Combine projeto e agent com **Executando**, **Aguardando**, **Serviços** ou **Alertas**. Os números
  contam cartões dos projetos e agents selecionados. Uma sessão sem estado confirmado aparece em
  **Todos**. **Executando** inclui as sessões em segundo plano. **Aguardando** inclui a fila e os
  pedidos de permissão. Os serviços têm filtro próprio e ficam fora da seleção de um agent específico.
- **Alertas** reúne pedidos de permissão, perguntas, entregas retidas, tarefas sem atividade acima do
  limite e sessões cuja última linha é um erro. Um alerta pode também aparecer em outro filtro.
- Com até três cartões de tarefas ou sessões na grade, a **Linha do tempo** reúne os oito eventos mais
  recentes com horário conhecido. Clique em um evento para focar o cartão. Sem filtros e com até três
  cartões no mural, aparecem também as cinco últimas tarefas concluídas ou com falha.

## Estado das sessões do terminal

Em **Configurações → Conexões → Ligar as CLIs**, ative **Eventos de sessão** por CLI para o Claude Code,
Codex ou Oh My Pi (também disponível em Sistema). Abra uma nova sessão no terminal depois da instalação.
Se o Codex pedir confirmação, revise e autorize o hook em `/hooks`. No Windows, por enquanto só o do Oh My
Pi é instalado ([Windows](../../comecar/windows.md#pendentes-conhecidos)).

Com eventos, uma sessão de projeto cadastrado aparece na abertura e passa por **Em execução**,
**Aguardando prompt** e **Encerrada** de acordo com o ciclo da CLI. Se um evento se perder ou a CLI fechar
abruptamente, o estado do hook expira em 30 minutos e o Mural volta a usar a atividade recente do histórico.
**Aguardando prompt** deixa de valer quando o histórico da sessão, ou de um subagente dela, é gravado mais
de 5 segundos depois do sinal: o aviso do turno seguinte pode ter se perdido, e o app não supõe que ela está
em execução. A sessão fica sem estado até o próximo
evento do hook. Veja também [Em segundo plano](#subagents-em-segundo-plano). Sessões encerradas seguem a janela de atividade do Mural. A varredura do histórico também preenche a
conversa, o modelo e os subagentes assim que os encontra.

Os hooks enviam só o agente, o ID da sessão, a pasta, o evento e, no fim do turno, quantos subagents seguem em
segundo plano (só o número) ao daemon local. Precisam de um daemon
em execução e de um binário `av` da mesma versão. O daemon ignora eventos de CLIs desativadas. As tarefas
gerenciadas pelo agent-vision continuam aparecendo pelos próprios eventos de tarefa.

### Subagents em segundo plano

Quando o turno do chat principal acaba com subagents ainda trabalhando, a sessão fica **Em segundo plano · N**,
com uma ampulheta, e não em **Aguardando prompt**. N é quantos rodavam no fim daquele turno: não diminui
enquanto eles acabam, só no fim do próximo turno. Quando um subagent acaba, a CLI acorda a sessão, que volta a
**Em execução** e depois a um dos dois estados.

- O histórico dos subagents andar não muda o estado. Uma resposta nova da própria sessão, mais de 5 segundos
  depois do sinal e sem evento do hook, o apaga, como em **Aguardando prompt**.
- Os 30 minutos contam da última gravação de um subagent: um subagent longo que segue gravando mantém o estado.
  Um que fique mais de 30 minutos sem gravar nada (um comando longo, por exemplo) deixa o estado expirar.
- Só o Claude Code informa isso, e foi verificado na versão 2.1.332 em `claude -p`. No Codex, no Oh My Pi e em
  versões do Claude Code que não informem, o fim do turno continua sendo **Aguardando prompt**.
- Só subagents contam. Um comando Bash em segundo plano (que o Claude Code informa como `shell`) não muda o
  estado, e a sessão aparece como **Aguardando prompt**.

## Narração

O narrador usa um modelo pequeno (por padrão o Spark do llama-swap) para destacar novidades de tarefas, chats e sessões
locais do Claude Code, Codex e Oh My Pi enquanto o mural está aberto. Nas sessões locais, ele
acompanha o que as CLIs acrescentam ao histórico após a abertura do mural. As sessões novas
são descobertas na próxima varredura do indexador. As falas são frases resumidas; o resultado
original da ferramenta continua na conversa. Cada fala fica gravada no [diário](diario.md#falas-gravadas)
e o mural carrega as recentes ao abrir.

No mural, o narrador é um ícone no cabeçalho. O desenho mostra o modo (desligado, texto, texto e
voz) e o ponto, a conexão: verde quando está pronto, piscando ao conectar e vermelho quando o Spark
ou a voz estão indisponíveis. Passe o mouse para ler o estado, ou abra o menu para ver o estado e
trocar o modo e o intervalo. O ícone fica no mural mesmo com a narração desligada, para religar.

A fala de uma tarefa ou sessão que está no mural aparece no topo do cartão dela (as duas mais
recentes, com horário); a de uma subtarefa sem cartão próprio aparece no cartão da tarefa mãe. As
falas de quem não tem cartão no mural aparecem num balão **Falas de fora do mural**, que só existe
quando há alguma: as três mais recentes, com horário e origem (**Abrir origem** leva à conversa), e
**Ver mais** abre até 12 delas, recebidas nesta janela do app. A fala mais nova aparece no topo.

O padrão é **Texto**, em lotes de até uma fala a cada 15 segundos quando houver novidade. No
ícone ou em **Configurações → Monitoramento → Narrador Spark**, você pode desligar a
narração, escolher **Texto e voz** ou mudar o intervalo. No modo **Texto e voz**, o
texto continua visível e a voz usa a síntese do sistema quando disponível. Na mesma seção de
configurações, **Modelo e prompt da narração** permite editar o modelo,
o endereço da API, a chave, a temperatura, o limite de tokens, o tempo limite e o prompt. **Testar
narração** usa uma mensagem de exemplo sem salvar. **Carregar padrões** preenche os valores
iniciais. Depois de salvar, os ajustes valem para o próximo lote.

### Provedor do modelo

O endereço é o de uma API compatível com OpenAI (`/chat/completions` com `response_format`
`json_schema`). Pode ser local, em `http://` só em loopback, ou externa, só em `https://`. O campo
**Provedor** preenche endereço, modelo e chave de uma vez, e tudo continua editável:

- **Local (llama-swap)**: os padrões do daemon (`AV_LIVE_NARRATION_URL` e `AV_LIVE_NARRATION_MODEL`).
- **OpenCode Go (Beam Free)**: `https://opencode.ai/inference/go/openai/v1`, modelo `beam-free` e a
  chave salva.

**Listar modelos** busca `<endereço>/models` com a chave do rascunho e abre **Modelos disponíveis**, só
com os de chat; os que a API marca como capazes de saída JSON aparecem com **saída JSON**, que a
narração exige.

**Esforço** vai para a API em `reasoning_effort` (`none`, `minimal`, `low`, `medium` ou `high`). Em
**Padrão** o campo não vai, e no llama-swap o raciocínio fica desligado (`enable_thinking: false`), que dá
falas mais rápidas; escolhido um esforço, o modelo raciocina conforme ele.

A **Chave da API** tem três formas:

- **Chave salva**: cole a chave e clique em **Salvar chave**. O daemon a grava em
  `<pasta do banco>/secrets/live-narration.key`, com permissão 0600 numa pasta 0700, como o arquivo
  `token`, fora do banco e das exportações. A chave fica presa ao host do endereço em que foi salva: se o
  endereço mudar de host, ela não é enviada até você salvar outra. A tela nunca mostra a chave de novo,
  só o host; **Apagar chave** remove o arquivo.
- **Variável**: o nome de uma variável do ambiente do daemon, lida a cada chamada.
- **Comando**: um comando que imprime a chave, como nas
  [conexões](../../conceitos/seguranca.md#conexões-e-skills).

Em todas, o valor vai só no cabeçalho `Authorization`, nunca em log, banco ou resposta da API.

### Conversa contínua

Cada janela do mural mantém uma conversa com o modelo: cada lote vai junto com os lotes e as respostas
anteriores, para o modelo não repetir uma fala e poder dar continuidade ("o teste que falhou agora
passou"). A conversa recomeça quando passa da **Duração da conversa** (padrão 10 minutos), quando o
contexto passaria do **Limite da conversa** (padrão 16 000 tokens, contados pela `usage` da API ou
estimados) e quando o endereço, o modelo, o prompt ou o idioma mudam. Com duração 0, cada lote é um chat
novo. A conversa fica só na memória da janela e nunca é gravada; cada uma manda à API externa um
`x-opencode-session` próprio.

Uma conversa mais longa repete mais tokens a cada lote. Provedores com cache de prompt (e o llama.cpp do
llama-swap) reaproveitam o começo repetido, mas um modelo pequeno pode se perder com o contexto cheio:
se as falas piorarem, diminua o limite.

Com uma API externa, os eventos do lote (mensagens, saídas de ferramentas e erros, até 520 caracteres
cada) saem da máquina e cada chamada conta no limite ou no custo do provedor.

## Cartões

- **Tarefas**: um cartão por tarefa rodando ou na fila, com as últimas mensagens, ferramentas e erros do
  agent, tempo, tokens e custo quando disponíveis. As mensagens usam Markdown. Chamadas consecutivas
  de ferramentas ficam em um bloco com a ação mais recente, identificada pelo nome e pelo comando.
  Abra o bloco para ler os detalhes disponíveis no histórico do mural. O número de chamadas se refere
  às linhas recentes, sem contar a sessão inteira.
  **Atividade por cartão no Ao vivo** (Configurações → Monitoramento: 12, 24 ou 40 linhas; padrão 24) diz
  quantas linhas o cartão mostra; em foco, ele mostra até 80. Uma tarefa na fila diz por que ainda não começou, e uma tarefa sem eventos
  há mais que o limite ganha o aviso de tarefa parada (ver [Quadro](quadro.md#o-que-cada-execução-mostra)).
- **Sessões locais**: na mesma grade entram as sessões das CLIs mexidas há pouco, com as últimas linhas
  (até 40, lidas do fim do histórico, no mesmo formato dos cartões de tarefa),
  o projeto, o modelo e há quanto tempo estão abertas. "Há pouco" é a **Janela de sessão ativa no Ao
  vivo** (Configurações → Monitoramento: 1, 2, 5, 10, 15, 30 ou 60 min; padrão 5 min). A sessão de uma tarefa
  do av fica de fora, porque a tarefa já está no mural.
- Sem nada rodando, o mural oferece **Delegar tarefa** e lista as últimas tarefas concluídas ou com
  falha.

## Ajudantes

Os **ajudantes** de um cartão ficam numa faixa dentro dele, e não como cartões soltos:

- os subagents de uma sessão local: as sessões filhas mexidas na mesma janela, de qualquer nível, no
  máximo 12;
- as subtarefas de uma tarefa: as ativas e as que terminaram nos últimos 5 min.

A faixa começa aberta, com uma linha para cada ajudante: a última coisa que fez, o modelo ou agent, o
tempo e o link para a tela dele. Recolhida, mostra só a contagem e um ponto por ajudante (cheio
enquanto trabalha). No modo foco, a faixa vira uma coluna ao lado, com as últimas linhas de cada
ajudante.

- Um subagent ativo mantém a sessão mãe no mural mesmo com o arquivo dela parado.
- **Subtarefas como cartões** (a escolha fica em `av.live.subtaskCards`, desligada por padrão) dá
  também um cartão próprio a cada subtarefa. Uma subtarefa cuja mãe já terminou sempre aparece como
  cartão.
- Os subagents internos da CLI de uma tarefa (a ferramenta Agent, por exemplo) continuam só como linha
  de ferramenta no cartão da tarefa.

## Serviços

Os **serviços com processo** (preparando, iniciando, rodando, pronto ou parando) ficam numa faixa
própria abaixo das tarefas e sessões, um cartão cada:

- nome, estado, porta (com link), tempo no ar, memória e CPU do grupo de processos (ver
  [Consumo de recursos](../../referencia/consumo-de-recursos.md)), PID e projeto;
- os botões de abrir o log na janela **Serviços**, reiniciar e parar;
- o corpo mostra o fim do log ao vivo em forma compacta, uma entrada por linha (nível, logger sem o
  pacote e mensagem; contexto e thread ficam só na janela Serviços), com o stack trace recolhido na
  entrada do erro (a exceção e quantas linhas vieram depois).

A altura acompanha o conteúdo até o limite de rolagem. **Configurações → Serviços → Mostrar o consumo dos
serviços** desliga a memória e a CPU. A janela Serviços em si está em [Serviços](../servicos.md).

## Foco e faixas

- O botão de **foco** de qualquer cartão (serviço, tarefa ou sessão) o mostra na área inteira; o mesmo
  botão ou `Esc` volta ao mural.
- O título de cada faixa (jobs; serviços; tarefas e sessões) recolhe ou mostra os cartões dela, e a escolha
  fica em `av.live.collapsed`.
