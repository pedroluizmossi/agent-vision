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
mostra os jobs em segundo plano (operações da [Atividade](atividade.md)),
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
Codex, Oh My Pi ou Antigravity (também disponível em Sistema). Abra uma nova sessão no terminal depois da instalação.
Se o Codex pedir confirmação, revise e autorize o hook em `/hooks`. No Windows, os hooks do Codex e do
Antigravity usam o Windows PowerShell (o do Antigravity não foi testado lá). Os hooks do Claude Code e do Oh My Pi abrem o AV diretamente.

Com eventos, uma sessão de projeto cadastrado aparece na abertura e passa por **Em execução**,
**Aguardando prompt** e **Encerrada** de acordo com o ciclo da CLI. No Antigravity, a sessão aparece na primeira
mensagem, e não há aviso de encerramento. Se um evento se perder ou a CLI fechar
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
- Só o Claude Code informa isso, e foi verificado na versão 2.1.332 em `claude -p`. No Codex, no Oh My Pi, no Antigravity e em
  versões do Claude Code que não informem, o fim do turno continua sendo **Aguardando prompt**.
- Só subagents contam. Um comando Bash em segundo plano (que o Claude Code informa como `shell`) não muda o
  estado, e a sessão aparece como **Aguardando prompt**.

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
- as subtarefas de uma tarefa ou de um chat: as ativas e as que terminaram nos últimos 5 min;
- os [subagentes que a CLI abriu](tarefa.md#subagentes-da-cli) na tarefa ou no chat (a ferramenta `Agent` do Claude Code,
  por exemplo), pelo mesmo tempo. O clique abre a conversa dele ao lado da conversa da tarefa.

A faixa começa aberta, com uma linha para cada ajudante: a última coisa que fez, o modelo ou agent, o
tempo e o link para a tela dele. Recolhida, mostra só a contagem e um ponto por ajudante (cheio
enquanto trabalha). No modo foco, a faixa vira uma coluna ao lado, com as últimas linhas de cada
ajudante.

- Um subagent ativo mantém a sessão mãe no mural mesmo com o arquivo dela parado.
- **Subtarefas como cartões** (a escolha fica em `av.live.subtaskCards`, desligada por padrão) dá
  também um cartão próprio a cada subtarefa. Uma subtarefa cuja mãe já terminou sempre aparece como
  cartão.
- Um subagente da CLI não é uma tarefa do agent-vision: não ganha cartão próprio nem conta nos limites de subtarefas.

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
