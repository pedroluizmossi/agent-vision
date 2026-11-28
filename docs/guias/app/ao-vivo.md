# Mural ao vivo

O **Mural ao vivo** (`#/live`, **Ao vivo** no cabeçalho) mostra, lado a lado, o que está rodando agora:
tarefas, sessões locais das CLIs e serviços, com a saída atualizada pelo WebSocket.

## Narração

O narrador usa um modelo pequeno (por padrão o Spark do llama-swap) para destacar novidades de tarefas, chats e sessões
locais do Claude Code, Codex e Oh My Pi enquanto o mural está aberto. Nas sessões locais, ele
acompanha o que as CLIs acrescentam ao histórico após a abertura do mural. As sessões novas
são descobertas na próxima varredura do indexador. As falas são frases resumidas; o resultado
original da ferramenta continua na conversa.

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
ícone ou em **Configurações → Tarefas → Monitoramento → Narrador Spark**, você pode desligar a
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
  chave na variável `OPENCODE_API_KEY` do daemon. Troque o modelo por outro do plano (como
  `deepseek-v4.1-flash`) quando quiser.

A **Chave da API** é só uma referência: o nome de uma variável do ambiente do daemon ou um comando que
imprime a chave, como nas [conexões](../../conceitos/seguranca.md#conexões-e-skills). O valor vai só no
cabeçalho `Authorization` e nunca é salvo. Cada janela do mural manda à API externa um
`x-opencode-session` próprio, e cada lote é uma chamada nova, sem o histórico das falas anteriores.

Com uma API externa, os eventos do lote (mensagens, saídas de ferramentas e erros, até 520 caracteres
cada) saem da máquina e cada chamada conta no limite ou no custo do provedor.

## Cartões

- **Tarefas**: um cartão por tarefa rodando ou na fila, com as últimas mensagens, ferramentas e erros do
  agent, mais tempo e custo. Uma tarefa na fila diz por que ainda não começou, e uma tarefa sem eventos
  há mais que o limite ganha o aviso de tarefa parada (ver [Quadro](quadro.md#cartões)).
- **Sessões locais**: na mesma grade entram as sessões das CLIs mexidas há pouco, com as últimas linhas,
  o projeto, o modelo e há quanto tempo estão abertas. "Há pouco" é a **Janela de sessão ativa no Ao
  vivo** (Configurações → Tarefas: 1, 2, 5, 10, 15, 30 ou 60 min; padrão 5 min). A sessão de uma tarefa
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
própria no topo do mural, um cartão cada:

- nome, estado, porta (com link), tempo no ar, memória e CPU do grupo de processos (ver
  [Consumo de recursos](../../referencia/consumo-de-recursos.md)), PID e projeto;
- os botões de abrir o log na janela **Serviços**, reiniciar e parar;
- o corpo mostra o fim do log ao vivo em forma compacta, uma entrada por linha (nível, logger sem o
  pacote e mensagem; contexto e thread ficam só na janela Serviços), com o stack trace recolhido na
  entrada do erro (a exceção e quantas linhas vieram depois).

Com poucos cartões, eles crescem para ocupar a tela. **Configurações → Aparência → Mostrar o consumo dos
serviços** desliga a memória e a CPU. A janela Serviços em si está em [Serviços](../servicos.md).

## Foco e faixas

- O botão de **foco** de qualquer cartão (serviço, tarefa ou sessão) o mostra na área inteira; o mesmo
  botão ou `Esc` volta ao mural.
- O título de cada faixa (serviços; tarefas e sessões) recolhe ou mostra os cartões dela, e a escolha
  fica em `av.live.collapsed`.
