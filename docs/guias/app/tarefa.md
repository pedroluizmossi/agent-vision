---
id: tarefa
title: Detalhes da tarefa
title_en: Task details
category: tutorial
order: 50
icon: ListChecks
routes: ["/tasks/$taskId", "/machines/$machineId/tasks/$remoteId"]
---

# Tela da tarefa

Abra a tarefa pelo [Quadro](quadro.md) para acompanhar a conversa e a linha do tempo (`#/tasks/<id>`).
Se a execução parar, confira as [perguntas do agent](#perguntas-do-agent) e as [falhas](#falhas).
Quando terminar, leia o [resultado](#resultado) e [revise as mudanças](#revisar-mudanças)
antes de mesclar. Para abrir um arquivo ao lado da conversa, veja [Arquivos da tarefa](../arquivos-da-tarefa.md).

## O que fazer em cada estado

| Estado | O que fazer |
| --- | --- |
| **Na fila** | veja o motivo da espera nos [detalhes](#detalhes). [**Começar agora**](#começar-agora) pula a fila |
| **Rodando** | acompanhe, ou mande uma mensagem para mudar o rumo: ela [entra no turno](#campo-da-conversa) |
| **Aguardando subtarefas** | nada, se não houver pergunta: o resultado delas abre outro turno sozinho |
| **Entrega retida** | leia o motivo no topo e use **Tentar de novo** |
| **Para revisar** | confira o diff e escolha [**Mesclar** ou **Descartar**](#revisar-mudanças) |
| **Concluída** | leia o [resultado](#resultado). Sem worktree, as edições já estão na pasta |
| **Falhou** | veja a causa e a ação em [Falhas](#falhas) |
| **Cancelada** | mande outra mensagem para continuar, ou reenvie como tarefa nova |

O significado exato de cada estado está em [Ciclo da tarefa](../../conceitos/ciclo-da-tarefa.md#estados).

## Ditar uma mensagem

Ative **Ditado por voz** em **Configurações → Conversa → Voz**. Um microfone aparece junto aos anexos: clique nele e fale — o
texto entra direto na caixa da mensagem enquanto você fala e é ajustado ao concluir. O ditado nunca envia a mensagem sozinho.
No primeiro uso, permita o acesso ao microfone.

Pelo teclado, **Ctrl+Shift+Espaço** faz o mesmo na conversa em foco. Um toque começa e o seguinte conclui. Segurando, basta
falar e soltar. A combinação muda em **Configurações → Atalhos**. **Esc** no campo cancela a gravação e remove o trecho ditado
sem apagar o que já estava no rascunho.

A gravação começa no clique, mesmo com o reconhecimento ainda carregando: o texto aparece na caixa assim que ele fica pronto,
com o que você já disse. Se o reconhecimento falhar no meio, o texto já transcrito permanece no rascunho.
Um pedido de permissão do agent no meio da fala não a interrompe (enquanto a caixa está fora da tela, a prévia aparece na barra
de gravação). Sair da conversa descarta o ditado.

O ditado para sozinho, mantendo o texto no rascunho, quando:

- passa um minuto sem uma palavra nova, ou sem fala quando o modelo não envia parciais;
- a janela é minimizada ou fica escondida;
- o microfone é desconectado.

Se o microfone não mandar som por 5 segundos, a barra de gravação avisa que ele pode estar mudo.

### Escolher o modelo

**Modelo do ditado** diz quem reconhece a fala. Ele fica em **Configurações → Conversa → Voz** e, com um plugin de fala ligado, também na seta ao lado do
microfone.

- **Neste computador (TinyASR)** é o padrão. O áudio não sai da máquina.
- Os outros modelos vêm de [plugins](../plugins.md). O áudio, o vocabulário e os nomes do projeto e da branch vão para o plugin, que pode mandá-los a um serviço
  na internet, com a sua conta e o preço dele. Cada ditado vai até 10 minutos.

Alguns plugins só mostram o texto quando você para. Se o plugin escolhido estiver desligado, o ditado diz o motivo, sem trocar de modelo sozinho.
Para criar um, veja [Reconhecer a fala do ditado](../escrever-um-plugin.md#reconhecer-a-fala-do-ditado).

### Idioma, microfone e vocabulário

- **Idioma do ditado** aceita português, inglês, espanhol e italiano. No TinyASR, **Automático** escolhe um deles
  depois de ouvir cerca de 3 segundos de fala, e vale para o ditado inteiro: em falas curtas, prefira escolher o idioma. Num plugin, quem
  descobre o idioma é o modelo dele.
- A seta ao lado do microfone escolhe a entrada de áudio e guarda o **vocabulário do projeto**, um termo por linha. Para ensinar
  uma grafia, use `cargo toml = Cargo.toml`. O reconhecimento dá preferência a esses termos, ao nome do projeto e às palavras
  da branch. O texto final usa a grafia deles e a dos arquivos do projeto.
- **Limpar o ditado** tira hesitações e palavras repetidas em seguida.

### Downloads e privacidade

O [TinyASR](https://github.com/dkaraush/tinyasr) reconhece a fala no seu computador, e o áudio não sai dele. O primeiro uso
baixa o modelo do GitHub: cerca de 35 MB para um idioma, ou 72 MB no automático. Depois disso o ditado funciona sem rede, enquanto
o navegador mantiver os modelos em cache.

## Cabeçalho e painel

O cabeçalho é uma linha só: o título, o estado e as ações. À direita ficam **Detalhe da conversa**, **Arquivos** e o
botão que mostra ou esconde o painel ao lado. A conversa fica sempre no centro. O [chat](chat.md) usa esta mesma
tela, e a [sessão local](sessoes.md), o mesmo cabeçalho; em largura estreita as ações descem juntas para a linha
de baixo. Na tarefa encerrada, **Reenviar como nova** e **Continuar em tarefa nova** ficam no menu **Mais**.

O painel ao lado tem três abas: **Detalhes | Linha do tempo | Comunicação**. Só a aba ativa mostra o
nome; as outras mostram o ícone, com o nome ao passar o mouse. Escolher uma aba abre o
painel, e a escolha fica em `av.taskView`. O agent, o papel, o id, **Copiar pedido** e os links para a tarefa
refeita e para quem delegou ficam no topo de **Detalhes**.

**Detalhe da conversa** escolhe quanto a conversa mostra, e a escolha vale para todas as conversas (também em
Configurações → Conversa → Mensagens):

- **Normal**: as respostas e as ferramentas, sem o raciocínio do modelo.
- **Pensamento** (padrão): também o raciocínio. Enquanto o agent pensa, o texto aparece no lugar de **Trabalhando…**; depois ele fica
  recolhido na conversa.
- **Detalhado**: também as linhas técnicas da CLI (sessão aberta, stderr, erros).

### Raciocínio do Claude Code

O Claude Code mostra um resumo do raciocínio, em geral em inglês. Sozinha, a CLI o manda vazio, então o agent-vision pede o
resumo (`--thinking-display summarized`). O modelo decide quando pensar: entre uma ferramenta e outra pode não haver nada, e a
conversa segue em **Trabalhando…**. O que o agent diz a você no meio do turno, como a resposta a "falta muito?", aparece
como mensagem, fora do raciocínio. Para desligar o resumo, use `AV_CLAUDE_THINKING_SUMMARY=0`
([Variáveis de ambiente](../../referencia/ambiente.md)).

### Raciocínio do Codex

O Codex mostra só um resumo do raciocínio, que aparece enquanto é escrito. Com os modelos novos ele não pede esse resumo ao
provedor sozinho, então o agent-vision pede (`model_reasoning_summary="auto"`). Se o seu `config.toml` do Codex já tem
`model_reasoning_summary`, vale o seu, inclusive `none`. O modelo decide se há o que resumir: uma tarefa simples pode não
mostrar nada. Para desligar, use `AV_CODEX_REASONING_SUMMARY=0` ([Variáveis de ambiente](../../referencia/ambiente.md)).

## Conversa, linha do tempo e comunicação

- **Conversa**: o chat da tarefa. Enviar mensagem continua a conversa na mesma sessão. A resposta do
  agent aparece enquanto é escrita. Ao terminar, cada resposta mostra a hora em que acabou (a dica diz quando começou) e **Copiar resposta**; os arquivos anexados aparecem no pedido.
  O texto que chega com a conversa aberta entra palavra a palavra, sem nunca ficar mais de ~0,3 s atrás
  do que já chegou; o histórico aparece parado, e a resposta ao vivo vira o texto gravado sem piscar.
  Ao terminar a animação de entrada, os blocos liberam a rolagem manual e as ações de copiar e baixar.
  Um bloco de comando também tem [Executar](terminais.md#executar-um-comando-da-conversa), e o resultado aparece embaixo dele.
  **Entrada do texto** e **Cursor ao escrever** (Configurações → Aparência) mudam o efeito ou o
  desligam, e **Reduzir animações** desliga os dois. O mesmo vale para a conversa das sessões locais.
  Chamadas de ferramenta seguidas (e o raciocínio entre elas) viram um bloco de uma linha, com o que fizeram, as linhas
  a mais e a menos, quantas falharam e quanto levaram ("Rodou 18 comandos, editou 3 arquivos +12 −4 · 8 com erro · 2 min"),
  para o texto do agent se destacar. Edições e leituras contam arquivos diferentes. Enquanto a tarefa roda, o
  comando de agora fica na [linha acima do campo](#campo-da-conversa); o bloco só mostra um comando se outro rodar junto. **Ferramentas na conversa**, em Configurações → Conversa → Resultado das ferramentas, deixa os blocos
  fechados, abre só o do trabalho atual ou abre todos.
  Aberto, o bloco mostra primeiro os arquivos mudados, cada um com os diffs dele (ver
  [Chat](chat.md#no-campo-da-conversa)), e depois as chamadas. No
  [Code Mode do Claude Code](terminais.md#code-mode-do-claude-code), as chamadas ficam em passos, um por script. Três ou
  mais comandos que só mudam nos argumentos viram uma linha com a quantidade (**×20**), que abre cada um. Cada chamada é uma
  linha baixa com o comando sem o embrulho do shell (`zsh -lc "..."`) e sem o caminho da pasta da tarefa, e abre a
  entrada inteira e a saída; uma chamada que falhou leva só uma marca de erro.
  Imagens que uma ferramenta devolve (um print de MCP, um PNG que o agent leu) aparecem em miniatura abaixo dela,
  mesmo com o bloco fechado, e nunca como texto. As de um bloco ficam lado a lado, cada uma com o nome do arquivo que a ferramenta leu, quando ela diz. Juntas, elas são miniaturas; **Tamanho das imagens** (Configurações → Conversa → Resultado das ferramentas) as deixa grandes. Clicar abre o
  [visualizador](#visualizador-de-imagens). **Imagens das ferramentas** (Configurações → Conversa → Resultado das ferramentas) as põe só dentro da
  ferramenta aberta. Valem as imagens em PNG, JPEG, GIF, WebP, AVIF e SVG de até 10 MB (SVG até 5 MB), até 8 por
  chamada (a sobra vira uma nota na saída), no Claude Code, no Codex (ferramentas de MCP), no Oh My Pi e no Antigravity. O Antigravity só
  informa o caminho do arquivo que leu: o daemon copia a imagem na hora, se ela estiver na pasta da tarefa ou na pasta
  da conversa dele (`~/.gemini/antigravity-cli/brain/<conversa>`); de outro lugar, não aparece. Um GIF aparece animado.
  A imagem que o Codex gera
  (`image_gen`) não vem no stream: no fim do turno, o daemon lê as de `~/.codex/generated_images/<sessão>/` gravadas
  durante o turno e as mostra como uma ferramenta `image_gen`, depois da resposta. Uma imagem que o agent cita na
  resposta (`![...](caminho)`) por caminho absoluto dentro da pasta da tarefa, ou da pasta de anexos dela, também aparece em miniatura. Na
  conversa aberta no terminal, a imagem fica só como `[imagem]` na saída. Um SVG (um diagrama do Excalidraw, um
  Mermaid exportado) aparece só como imagem, nunca como página: o script que ele leve não roda, e o anexo SVG não
  abre numa aba nova. O app desktop no Linux desenha AVIF só se o WebKitGTK instalado tiver suporte; sem ele, a
  miniatura vira **Imagem indisponível** (o anexo, o cartão com o nome). Uma imagem de fora citada na resposta pode
  ser AVIF, nunca SVG (ver [Segurança](../../conceitos/seguranca.md#conteúdo-não-confiável)).
  Um arquivo que o agent cita como link na resposta (`[mod.rs](file:///C:/projeto/src/mod.rs#L42)`, `src/mod.rs:42`) abre
  no editor da tarefa, na linha citada, se estiver na pasta dela; de fora, fica só o nome, com o caminho na dica.
  As respostas aparecem no fluxo da conversa. Ao encerrar a tarefa, o app mostra o cartão **Resultado**.
  O fim de cada turno diz quanto ele durou e custou e, se ele mudou arquivos, um único **Mudou N arquivos**
  com as linhas a mais e a menos, que abre a lista com os caminhos relativos à worktree ou à pasta da tarefa (ver
  [Chat](chat.md#no-campo-da-conversa)). As contagens vêm das edições registradas pelas ferramentas.
  Para o Codex, o daemon consulta os diffs no histórico local da sessão. O resultado de uma subtarefa chega numa
  linha própria, que abre com o resumo e o link dela.
  Enquanto a tarefa aguarda subtarefas, o fim da conversa diz quantas faltam. Com **Entrega retida**, o topo
  mostra o motivo e **Tentar de novo**; com subtarefas ativas, **Cancelar tudo** interrompe todas.
  Quando a CLI volta a falar sem mensagem sua (um comando que ele deixou em
  [segundo plano](../../conceitos/ciclo-da-tarefa.md#sessão-viva) terminou), a resposta abre com a
  linha **O agent voltou a falar sozinho**, que mostra o aviso da CLI. Os avisos do agent-vision no meio de um
  turno (o turno rodou sem a sessão viva, um comando foi encerrado) aparecem como **Aviso do agent-vision**.
  A linha **Avisado ao agent**, no começo de uma resposta, conta o que ele recebeu [junto da sua mensagem](#avisos-ao-agent).
- **Linha do tempo**: um bloco por turno, que é um pedido seu ou uma vez em que o agent voltou sozinho. Cada bloco traz a hora,
  a duração, o custo, os erros e uma faixa com o tempo gasto em ferramentas, no modelo, em compactação ou à sua espera.
  O tempo parado entre os turnos não entra. O último turno começa aberto; clicar num bloco (ou **Enter** nele) o abre ou fecha.
  - **Passos**: a barra compara a duração com a do passo mais longo do turno, e os que mais pesam ficam em destaque. A
    hora em que cada um começou aparece ao passar o mouse. Mensagem e pensamento não têm duração própria.
  - **O que aparece**: além das ferramentas e das mensagens, a troca de modelo, as perguntas do agent (a barra é o tempo até
    a resposta), as entregas de subtarefas, os comandos em segundo plano, as voltas na conversa, a ida ao terminal, os avisos
    do agent-vision, as novas tentativas depois de uma falha do provedor (com o motivo), a compactação do contexto, a mudança
    de esforço ou autonomia, a worktree mesclada ou descartada, a parada do agent-vision no meio do turno, o cancelamento
    (e quem cancelou) e a falha.
  - **Só ferramentas** filtra os passos, e **Agrupar rápidos** junta as chamadas seguidas de menos de um segundo.
  - **Ferramentas mais usadas** abre as chamadas e o tempo por ferramenta, com a mais lenta.
  - Em execução, a chamada que espera a anterior acabar (a troca de passo do plano, ler ou editar um arquivo ao lado de um
    comando) aparece como **na fila**, e essa espera não entra na duração dela.
- **Comunicação**: ver [Comunicação entre agents](comunicacao.md).

## Limite de compactação

Quando o contexto chega a um limite, a CLI resume a conversa sozinha e segue com o resumo. A
[linha do tempo](#conversa-linha-do-tempo-e-comunicação) mostra **Contexto compactado** nesse ponto.

**Por padrão, vale o que você já configurou em cada CLI.** Para mudar, abra **Configurações → CLIs** → página da CLI → **Compactação da
conversa** e escolha um valor para a CLI. É o único lugar: não há limite por projeto, preset ou conversa. A escolha vale para
todos os modelos da CLI e também para as conversas abertas, a partir da próxima mensagem. **Herdar da CLI** desfaz.

O anel embaixo do campo e a barra dos detalhes contam até esse limite, e a linha **Compacta em 600 mil** o mostra; passe o mouse nela para
ver de onde ele veio. Sem um limite configurado, a CLI usa o padrão dela, que não informa: a conta vai até a janela do modelo.

Para compactar antes do limite, use **Compactar** no anel ou em [O que ocupa o contexto](chat.md#o-que-ocupa-o-contexto).

De onde sai o valor herdado:

| CLI | Configuração lida |
| --- | --- |
| Claude Code | `CLAUDE_CODE_AUTO_COMPACT_WINDOW` no ambiente do daemon ou `autoCompactWindow` no `settings.json` da conta, geral ou por modelo |
| Codex | `model_auto_compact_token_limit` no `config.toml` |
| Oh My Pi | `compaction` no `config.yml`: `thresholdTokens`, `thresholdPercent` e `modelThresholds` |
| Antigravity | `AGY_CLI_AUTO_COMPACT_OVERRIDE` no ambiente do daemon, em tokens (`800000`, `800K`, `0.5M`) |

No Antigravity, uma porcentagem não vale na [sessão viva](../../conceitos/ciclo-da-tarefa.md#sessão-viva), e um valor menor que 100 mil
vira 100 mil. Um limite no arquivo de configuração do projeto continua valendo na CLI, mas não aparece no app. O Claude Code começa a
resumir um pouco antes do valor, para sobrar espaço.

## Achar um ponto da conversa

Os traços na borda da conversa são o índice dela: passe o mouse ou clique neles para abrir **Nesta conversa**, que lista
cada pedido seu, os turnos que o agent abriu sozinho e as subtarefas. Clique numa linha para ir até ela; a do que está na
tela fica marcada. A linha também mostra o que falhou, o que está rodando e o que espera uma resposta sua. Seus pedidos
têm destaque; subtarefas, resultados, aprovações e respostas a perguntas ficam menores, e resultados seguidos viram uma linha
só. Pare o mouse numa linha para ver ao lado o pedido, o começo da conclusão, o estado e a hora. Quando a lista não cabe na
margem, só o texto atrás dela fica embaçado. **Índice da conversa**, em Configurações → Conversa → Mensagens, deixa a lista aberta
quando há espaço (Automático) ou desliga.

- **Buscar**: `Ctrl+F` ou a lupa do cabeçalho procura em todos os pedidos e respostas, também nos que a tela ainda não
  carregou, sem diferenciar maiúsculas e acentos. `Enter` vai à próxima mensagem encontrada, `Shift+Enter` volta e `Esc`
  fecha. O conteúdo das ferramentas e o raciocínio ficam de fora.
- **Pular entre pedidos**: `Alt+↑` e `Alt+↓`. `Alt+P` leva à pergunta em aberto ou à falha que nenhum turno posterior resolveu.
- **Novo desde que você saiu**: a linha marca o primeiro trecho que você não viu, porque chegou com a conversa fechada, com a
  janela escondida ou abaixo do que estava na tela. Se a resposta cresceu, a linha fica entre as partes dela. Enquanto esse
  ponto está fora da tela, um botão leva até ele, com a seta para o lado certo, e diz o que há: **3 respostas novas** ou
  **Resposta continuou**. Uma pergunta em aberto (**Esperando você**) ou uma falha do trecho novo (**Falhou**) vem antes, e o
  clique leva até ela. O botão some quando você clica nele, vê o trecho novo, chega ao fim da conversa ou manda mensagem;
  com o trecho novo acima, também ao rolar para baixo. Se você já volta no fim da conversa, ele some sozinho em 5 segundos. Ele
  só reaparece numa próxima visita, se ainda houver algo que você não viu. A linha e a marca no índice ficam até você mandar
  mensagem. Recarregar o app esquece esse ponto. **Marcar o que é novo** (Configurações → Conversa → Mensagens) desliga a linha e o botão.
- **Subtarefa ao lado**: clicar numa subtarefa do índice, ou no botão dela numa entrega, abre a conversa dela no lugar do
  painel de detalhes, com o campo para falar com ela. Arraste a borda para mudar a largura. **Abrir subtarefa do índice**
  (Configurações → Conversa → Mensagens) troca o clique no índice para a tela inteira.
- **Agir sobre um trecho**: selecione o texto e use a barra que aparece ao lado dele. **Copiar** leva só o trecho, **Citar** o
  põe no campo como citação e **Perguntar em paralelo** abre a pergunta com ele, nas CLIs que têm esse recurso. O botão
  direito no trecho traz as mesmas ações, **Continuar em novo chat**, **Delegar a outro agent** e as ações que os plugins
  oferecem para mensagens. Num caminho das pastas da conversa, como `src/main.ts:42`, traz **Abrir arquivo**. Dentro de um
  bloco de comando, traz **Executar o bloco inteiro**, que roda o bloco inteiro, e não só o pedaço selecionado. **Barra ao
  selecionar texto** (Configurações → Conversa → Mensagens) desliga a barra; o menu continua.

## Campo da conversa

- **Enter** envia, **Shift+Enter** quebra a linha. Com o campo vazio, **↑** traz os pedidos anteriores
  (e **↓**, com o cursor no fim, volta).
- Com o agent trabalhando o campo continua livre: a mensagem **entra no turno**, e o agent a lê depois da etapa atual, sem
  parar o que está fazendo. Até lá ela fica na **fila**, com o aviso **Entra depois da etapa atual**. Com **Mensagem com o
  agent trabalhando** em **Espera na fila** (Configurações → Conversa → Mensagens), ou num comando da CLI (`/compact`), ela só sai quando o
  turno acaba bem, uma por turno, na ordem.
- A fila aparece numa faixa acima do campo: **Enviar agora** manda a
  mensagem sem esperar (com o agent parado, na hora; no meio de um turno, ela entra nele
  sem cancelar o trabalho, e o agent a lê depois da etapa atual; sem a
  [sessão viva](../../conceitos/ciclo-da-tarefa.md#enviar-agora), ela vai para o começo da fila com o aviso **Sai no fim
  deste turno**), as setas mudam a ordem, **Editar** traz a mensagem de
  volta para a caixa (e a tira da fila), o **X** só tira. Se o turno falhar ou for cancelado, a fila para até você
  mandar outra mensagem, usar **Enviar agora** ou tirar as da fila. A fila é do daemon: fechar o app não a perde.
- Quando só falta um comando em segundo plano, a mensagem da fila sai na hora, com as imagens, e o comando continua. A que
  pede para reabrir a CLI, como voltar ao esforço **Padrão**, espera e mostra **Sai no fim deste turno**.
- Com o agent trabalhando, uma linha acima do campo diz o que ele faz agora: **Rodando Bash** com o comando, há quanto tempo ele roda e há quanto tempo o **turno** está aberto.
  Ela também diz **Pensando…**, **Escrevendo…**, **O provedor do modelo falhou; tentativa 2 de 10** com o motivo
  (o aviso some quando o modelo volta), **Esperando você aprovar uma ferramenta** ou **Esperando você responder às perguntas do agent**.
  - **Livre para conversar**, com uma ampulheta: o agent só espera o que deixou rodando, e responde assim que você mandar uma mensagem. O comando
    aparece ao lado e continua. O campo diz o mesmo, o botão dele volta a ser **Enviar**, e **Parar** passa para o fim da linha. No Claude Code isso vale também para o comando de um script que passa de 3 segundos.
  - A linha fica até o fim do turno: entre um comando e outro ela mantém o último por um segundo e depois diz **Trabalhando…**.
  - Com várias ferramentas ao mesmo tempo, ela mostra o comando que segura o agent. **+1** abre a lista das outras.
  - **Subagente:** na frente do nome diz que a ferramenta é de um subagente.
  - Clicar no comando, ou numa ferramenta da lista, leva até ela na conversa, já aberta.
  - Quando um comando passa de 3 segundos, aparece a última linha que ele escreveu; clicar nela abre o fim da saída. Vale para o Claude Code, o Codex e o Oh My Pi
    com a sessão viva. **Saída do comando ao vivo**, em Configurações → Conversa → Resultado das ferramentas, desliga.
- **Mandar para o segundo plano** aparece nessa linha quando um comando passa de 3 segundos. O comando continua, e o agent
  volta a responder: use quando um teste ou uma compilação demora e você quer seguir a conversa. No Codex e no Oh My Pi o app
  faz isso com uma mensagem curta, que aparece na conversa. No Antigravity o botão não existe, porque a CLI solta o comando
  sozinha em até 10 segundos ([o que muda em cada CLI](../../conceitos/ciclo-da-tarefa.md#soltar-o-agent-de-um-comando)).
- **/** no campo vazio abre os comandos de barra da CLI, e **Alt+M** troca o modo da próxima mensagem (ver
  [Chat](chat.md#no-campo-da-conversa)).
- O [plano do agent](#plano-do-agent), quando ele monta um, fica numa faixa acima do campo, com essa linha dentro dela.
- **Parar** (o quadrado no lugar de Enviar enquanto o campo está vazio, o do fim da linha com o agent livre, ou **Esc** no campo) para o turno. As mensagens da fila voltam para a
  caixa sem ir ao agent, para você rever; a que tem anexo fica na fila, porque o anexo não volta para o campo. Com
  subtarefas ativas, parar também as cancelaria: o campo não oferece, e o cabeçalho (ou o topo do chat) mostra
  **Cancelar tudo**, que pergunta antes. O atalho muda em Configurações → Atalhos.
- O **+** à esquerda do texto junta **Anexar arquivo**, **Inserir referência** (o `@`) e **Comandos de barra** (a `/`). Quando o texto passa de
  uma linha, ele ocupa a largura toda, e os botões descem.
- **Anexar arquivo** (ou colar, ou arrastar para o campo): qualquer arquivo não vazio de até 10 MB. Cada imagem deixa
  no texto, onde está o cursor, um marcador como `[Imagem 1]`, com o mesmo número da miniatura; tirar uma imagem
  renumera as outras. O Codex recebe as imagens PNG, JPEG, GIF e WebP direto,
  e a sessão viva do Claude Code também, dentro da mensagem (até 3,75 MB cada e 12 MB somadas); o resto (SVG e
  AVIF, que os modelos não recebem como imagem, também), e tudo no Oh My Pi, vai pelo caminho e a CLI lê o
  arquivo. Uma planilha, um `.zip` ou um vídeo o agent abre com as ferramentas da sua máquina, se a
  [autonomia](../../referencia/autonomia.md) deixar. Imagens (PNG, JPEG, GIF, WebP, AVIF e SVG de até 5 MB) aparecem em
  miniatura, e um clique abre no [visualizador](#visualizador-de-imagens); PDF e texto UTF-8, como cartão que abre numa aba; os outros, como
  cartão que baixa o arquivo. Vale o conteúdo: um JPEG com nome `.png` aparece como imagem, e um `.png` que não é imagem vira cartão para baixar.
- **@** cita [arquivos e pastas](delegar.md) ou inclui [contexto do Git, tarefas e conversas](chat.md#contexto-na-mensagem). Para pedir ajuda a um
  [bot](bots.md), escolha o nome dele no mesmo menu.
- **Modelo e esforço**: o botão embaixo do campo, com o ícone do agent, mostra o que vale ("Sonnet 5.5 ·
  Alto", ou **Padrão** quando é o da CLI). O menu dele escolhe o **modelo** e, num submenu, o **esforço**
  da próxima mensagem em diante, sem criar outra tarefa. Os níveis de esforço seguem o
  modelo escolhido, com o padrão dele marcado, como no Delegar; escolha diferente da tarefa deixa o botão
  destacado. No Claude Code, trocar de modelo pouco depois de uma resposta pergunta antes: a conversa ainda está no
  cache do modelo atual, e a próxima resposta do outro relê tudo sem ele, mais lenta e mais cara. **Trocar de
  modelo** segue; **Manter o modelo** desiste. Passado o [prazo do cache](contas.md#prazo-do-cache-de-prompt) da conta
  (5 minutos ou 1 hora), troca sem perguntar. Trocar só o esforço nunca pergunta.
  Com o agent trabalhando, o menu mostra só o **esforço**. Ele acompanha a próxima mensagem, a fila mostra **Esforço: Alto**, e
  a troca não interrompe o que está rodando.
- No Claude Code, começar a digitar numa tarefa parada já abre a [sessão viva](../../conceitos/ciclo-da-tarefa.md#sessão-viva)
  dela, para a resposta não esperar a CLI subir. Não chama o modelo nem muda a tarefa, e uma falha não aparece.
- Embaixo do campo ficam a pasta, a branch, a **autonomia**, o modelo com o ícone do agent e o **contexto** ocupado, com a porcentagem até o
  [limite de compactação](#limite-de-compactação) ou, sem ele, até a janela que a CLI informa. Com o agent parado, a autonomia (**Somente leitura** ou **Total**) é um menu
  que vale da próxima mensagem em diante. Numa subtarefa, ela não passa da de quem a delegou. O
  modelo que respondeu só aparece quando não é o escolhido. No Codex ele é lido ao fim de cada turno.
- Um [subagente da CLI](#subagentes-da-cli) é uma linha que abre a conversa dele. Uma saída cortada (`AV_TOOL_OUTPUT_CHARS`) diz o
  tamanho que tinha, e um turno que parou antes de acabar diz por quê.
- Depois de um turno que falhou ou foi cancelado, **Repetir a última mensagem** manda o último pedido de
  novo, com os anexos e com o modelo, o esforço e a autonomia que você tiver escolhido para o próximo envio.
- Se o envio for recusado (por exemplo, worktree encerrada), o texto continua no campo.
- O rascunho fica guardado por tarefa: o texto, mesmo ao fechar o app; os anexos, as referências do `@` e a
  escolha de modelo, esforço e autonomia, ao trocar de aba e voltar, enquanto o app estiver aberto.

O lápis ao lado do título **renomeia** a tarefa: o nome aparece no lugar da primeira linha do pedido na
lateral, na paleta e nas abas do painel. Vazio volta à primeira linha.

### Companheiro no campo

**Companheiro no campo da conversa**, em Configurações → Conversa → Ajudas e mascotes, põe um mascote em cima do campo. Vem desligado. O app traz a coruja,
com a cor da CLI num detalhe, e a [Loja](loja.md) tem os outros: a coleção **Mascotes de sempre** instala o robô, o gato, o polvo, a raposa, a tartaruga e a
abelha de uma vez. Em **Um por CLI**, escolha quem é quem em **Mascote de cada CLI**, logo abaixo; a CLI sem escolha fica com a coruja.

**Sortear** põe um mascote diferente em cada conversa, ou a cada resposta. Em **Quem entra no sorteio**, desmarque os que você não quer. Com **A cada conversa**, ela
fica sempre com o mesmo mascote, que também aparece no Mundo.

Até a 0.45.0, todos vinham com o app. Se você usava um deles, o app o instala pela Loja ao atualizar. Sem internet, ou com a procura da Loja desligada, a coruja
fica no lugar.
Ele troca o ícone da linha de estado por um gesto; o texto, o tempo e os botões da linha continuam.

- **Trabalhando:** ele pensa, digita (na resposta e nas edições), usa a lupa (leituras e buscas) ou martela (comandos). Pesca
  enquanto algo roda em segundo plano e fica tonto quando o provedor falha.
- **Esperando você:** acena com um **?**, num pedido de permissão ou numa pergunta aberta.
- **Fim do turno:** comemora uma vez, se você viu o turno rodar, e descansa. Se a tarefa falhou, fica triste.
- **Blocos:** cada ferramenta do turno vira um bloco ao lado dele. As seguidas do mesmo tipo dividem um bloco, com o ícone e o
  número. Cabem oito blocos; **+N** conta as ferramentas anteriores. A que deu erro fica vermelha, com um X, e nunca entra no
  bloco das que deram certo. Numa coluna estreita os blocos somem.
- **Mascotes menores:** um por subagente da CLI trabalhando, até três.

A coruja usa o mesmo visual do [Mundo](ao-vivo.md#mundo): em **Pixel art**, ela também aparece em pixel art. A opção é **Visual do
Mundo e do companheiro**, em Configurações → Trabalho → Acompanhamento. Um mascote da [Loja](loja.md) tem o próprio desenho em qualquer
visual e entra nas mesmas listas. Se ele não traz um dos gestos, trabalha ou descansa no lugar dele.

**Reduzir animações** (Configurações → Aparência) deixa o companheiro parado, só com a troca de gesto.

## Subagentes da CLI

O agent de uma tarefa ou de um chat pode abrir subagentes da própria CLI (`Agent` no Claude Code, `spawn_agent` no Codex,
`task` no Oh My Pi, `invoke_subagent` no Antigravity). Cada um aparece em três lugares, com o estado, o tempo e a última ação:

- **na conversa**, numa linha onde ele foi aberto. O que ele faz não se mistura com a resposta do agent;
- **no painel de detalhes**, na seção **Subagentes**, com os que trabalham e os que terminaram;
- no **[Ao vivo](ao-vivo.md#ajudantes)**, embaixo da tarefa que os abriu.

Para revisar, implementar ou investigar em paralelo, o agent é orientado a abrir uma [subtarefa](../orquestracao.md) do
agent-vision, que usa os seus presets e modelos. O subagente da CLI fica para buscas rápidas e para o que precisa do contexto da
conversa ou de mudanças ainda sem commit. É uma preferência, não um bloqueio: se quiser um deles, peça.

O clique em qualquer um deles abre a conversa do subagente ao lado: o pedido, o raciocínio, as ferramentas, os resultados e a
resposta. Ela se atualiza sozinha enquanto ele trabalha e continua disponível depois. **Ocupar a tela inteira** dá mais espaço,
e o X volta para os detalhes da tarefa.

- **Interrompido** quer dizer que o turno acabou antes de ele terminar.
- **Parar** aparece, no painel, no subagente que está em segundo plano, nas CLIs que aceitam o pedido.
- O uso e o custo dele já estão nos da tarefa, e não aparecem separados.
- O app lê o histórico que a CLI grava no computador. Se você apagar esse histórico, a linha continua na conversa, mas os
  detalhes deixam de abrir.
- O que muda de uma CLI para outra está na [matriz de compatibilidade](../../referencia/paridade-entre-clis.md).

## Voltar, ramificar e perguntar em paralelo

Três ações mexem na conversa sem ser uma mensagem comum. Cada uma aparece só se a CLI da conversa a oferece
([Compatibilidade entre as CLIs](../../referencia/paridade-entre-clis.md)).

**Voltar para antes de uma mensagem.** Passe o mouse sobre uma mensagem sua e clique na seta de voltar. Ela e tudo o que veio
depois saem da conversa, e o agent não lembra mais delas. O texto volta para o campo, pronto para você editar e mandar de novo.
Se a mensagem levava a [tela atual](assistente.md#ao-lado-de-qualquer-tela), o campo não a mostra, mas o reenvio a leva; apagar tudo e
escrever outra mensagem a tira. A resposta a uma pergunta volta com a pergunta, para o agent saber o que você respondeu.
A tarefa precisa estar parada e sem mensagens na fila. A primeira mensagem não tem a seta: para mudá-la, use
**Editar e reenviar**.

No Claude Code e no Antigravity, o diálogo lista os arquivos que o agent editou desde aquela mensagem e pergunta se você quer
desfazê-los também. A opção começa desmarcada. Se você marcar:

- cada arquivo da lista volta a ser como era, e os que o agent criou são apagados;
- **as edições que você fez nesses arquivos desde então se perdem**;
- o que um comando mudou, como um `sed` ou um gerador de código, continua mudado.

**Perguntar em paralelo**, no menu **Mais**, responde com o que a conversa já sabe, mesmo com o agent trabalhando. A pergunta não
para o trabalho, não muda nada e não entra no histórico: a resposta só existe no diálogo.

**Ramificar a conversa**, no menu **Mais**, abre outra conversa que sabe tudo até ali, com a mensagem que você escrever. A
original fica como está. As duas usam a mesma pasta, então o que uma muda a outra vê. Com o ramo trabalhando na worktree da
original, ela não pode ser mesclada nem descartada até ele parar.

## Perguntas do agent

O Claude Code, o Codex e o Antigravity podem parar e perguntar com opções (no Claude Code, a ferramenta `AskUserQuestion`), em qualquer autonomia, numa
tarefa sua (sem pai, sem revisão, sem agenda ou repetição) com a sessão viva. As perguntas aparecem num cartão no
lugar do campo da conversa: cada uma com as opções (uma só, ou várias quando ela aceita) e
**Outra resposta**, para escrever a sua. **Enviar respostas** só vale com todas respondidas; **Pular** (ou **Esc**)
avisa o agent que você preferiu não responder, e ele segue sem. O cartão diz até que horas espera
(`AV_PERMISSION_TIMEOUT_SECS`, padrão 30 min). Enquanto isso, o cabeçalho da tarefa e os cartões do quadro e do Ao vivo
dizem **esperando a sua resposta**, e o app [avisa](notificacoes.md#quando-o-app-avisa) se você estiver em outra tela. Depois, a conversa mostra cada pergunta com a resposta dada.

Nas outras tarefas (subtarefas, revisões, agendadas, repetições, Oh My Pi e o modo por turno) essa ferramenta não
existe ou é negada na hora, e vale a pergunta no fim do turno.

### Pergunta no fim do turno

Se a ferramenta de perguntas faltar ou falhar, o agent pode perguntar no fim da resposta.
Você pode responder livremente, mesmo quando houver opções. O app reconhece uma resposta que começa por
"Pergunta:", ou que traz essa linha seguida das opções, depois de contar o que já foi feito:

```
Pergunta: Manter a coluna antiga?

- A) Manter por uma versão (recomendada)
- B) Remover agora
```

- **Na conversa**, cada opção é um botão acima do campo. Para outra resposta, escreva no campo.
- **Em qualquer tela**, a pergunta aparece em [**Aguardando você**](README.md#aguardando-você), e dá para responder ali.
- O app avisa com o texto da pergunta, pela opção **Espera a sua resposta** das [notificações](notificacoes.md#quando-o-app-avisa).
- A resposta é uma mensagem comum: abre outro turno na mesma sessão. Uma tarefa encadeada a esta espera por ele.

### Pergunta sem parar o trabalho

Quando precisa de uma informação ou decisão sua, o agent recebe a orientação de usar
[`question_create`](../../referencia/mcp.md#question_create), mesmo se a resposta for necessária para continuar.
Se ele repetir a mesma pergunta no fim do turno, o app mantém o cartão numerado para você responder uma vez.
A pergunta aparece no **Aguardando você** e num cartão acima do campo
da conversa, com o contexto, as opções e o motivo da recomendação. Podem ser até cinco abertas por tarefa.

- **Escolha uma opção ou escreva no campo da conversa.** Com uma pergunta aberta, o campo mostra **Respondendo à pergunta
  #1**, e a mensagem vale como resposta, com os anexos dela. Para falar de outra coisa e deixar a pergunta aberta, use o **X** desse aviso.
  Com várias abertas, o campo responde à mais antiga; **Responder pelo campo da conversa**, no cartão, escolhe outra.
  Comandos (`/compact`) e pedidos a um bot ou ao assistente não contam como resposta.
- **Você responde quando quiser.** Com o agent trabalhando, a resposta entra na [fila](#campo-da-conversa) e sai no fim do
  turno. Se ele a ler antes pela ferramenta, ela só chega de novo se tiver anexo, esforço próprio ou texto muito longo.
- **Ignorar**, no cartão, fecha a pergunta sem resposta, na conversa e no **Aguardando você**. Se o agent estiver trabalhando, ele é
  avisado no meio do turno; se estiver parado, nada é enviado. Quando era a última pergunta aberta, o que esperava por
  ela segue: a tarefa encadeada, a revisão automática e o item planejado. Não há como desfazer. A
  [pergunta no fim do turno](#pergunta-no-fim-do-turno) não tem esse botão.
- **Na conversa**, a sua resposta aparece com a pergunta citada acima dela. Copiar leva só a resposta.
- **Se ele terminar com perguntas abertas**, a tarefa mostra que fez uma pergunta, e a sua resposta abre outro turno.
- O agent pode mudar a recomendação ou desistir da pergunta, mas nunca responder nem ignorar por você.

### Desligar

A orientação vai no texto de sistema do agent, e `AV_AGENT_QUESTIONS=0` a desliga, com as ferramentas
([Variáveis de ambiente](../../referencia/ambiente.md)). O modelo decide quando perguntar. Uma subtarefa pergunta a quem a
delegou ([Comunicação entre agents](comunicacao.md)).

## Avisos ao agent

Entre uma mensagem e outra, algo pode mudar sem o agent perceber. O agent-vision conta a ele junto da sua próxima mensagem, e a conversa mostra
a linha **Avisado ao agent** com o que foi dito. Os avisos são:

| O que aconteceu | O que o agent fica sabendo |
| --- | --- |
| O pull request da conversa foi mesclado | que mudanças novas não entram mais nele |
| A branch da pasta mudou desde a última resposta | a branch de antes e a de agora. Não vale numa [worktree](../../conceitos/worktrees.md), que tem a branch dela |
| Outra tarefa está trabalhando na mesma pasta | qual é, e que mudanças estranhas podem ser dela. Uma tarefa só leitura não conta |
| O agent-vision parou no meio do turno anterior | que o turno foi cortado, e quais comandos podem seguir rodando |
| Um servidor MCP não abriu | qual, para ele não procurar as ferramentas. O que só pede login não conta, e o Oh My Pi [não informa](../../referencia/paridade-entre-clis.md) |

Cada aviso sai uma vez, e volta só se a situação mudar de novo. Ele nunca abre um turno: se você não escrever, nada é enviado. Comandos de barra e
mensagens que entram no meio do turno vão sem avisos. Para desligar, use **Avisar o agent do que mudou em volta da conversa**
([Ajudas ao agent](../../referencia/configuracoes-do-app.md#ajudas-ao-agent)).

## Sugestões do agent

Às vezes o agent nota algo que não faz parte do pedido, como um erro noutro arquivo. Em vez de mexer ali, ele sugere uma tarefa, que aparece num
cartão acima do campo com o motivo e o pedido completo. Nada começa sem o seu clique:

- **Abrir tarefa**: cria uma tarefa separada, com o mesmo agent e modelo. Se a pasta for um repositório Git e a autonomia for **Total**, ela
  roda isolada numa [worktree](../../conceitos/worktrees.md), e a conversa atual segue como está.
- **Fazer aqui**: manda o pedido para esta conversa. Com o agent trabalhando, ele espera na [fila](#campo-da-conversa).
- **Guardar no backlog**: cria um item no [planejamento](backlog.md) do projeto.
- O **X** dispensa a sugestão. O agent não pode repetir uma que você já resolveu.

Ficam no máximo três abertas por conversa. Com a worktree já mesclada ou descartada, o cartão fica sem **Fazer aqui**, porque a conversa não recebe
mais mensagens. Numa conversa concluída, ele volta quando você a reabre.

### Resumo e próximos passos

Ao fechar um trabalho de várias etapas, o agent pode deixar um cartão com o resultado em uma frase e até três próximos passos. Clicar num passo
põe o texto no campo da conversa, para você ajustar e enviar. O cartão some quando a conversa segue.

As duas ajudas valem nas conversas que falam com você, e não em subtarefas, bots ou passos de workflow. Para desligar, veja
[Ajudas ao agent](../../referencia/configuracoes-do-app.md#ajudas-ao-agent).

## Plano do agent

Quando o agent monta uma lista de passos (a `update_plan` do agent-vision no Claude Code, o plano do
Codex, o `todo` do Oh My Pi, o `update_steps` do Antigravity), ela aparece numa faixa acima do campo: **Plano · 2 de 5 feitos**, com o passo em andamento quando está recolhida. Clicar abre a
lista, que rola quando é longa e já começa no passo de agora. Os passos feitos no começo viram uma linha, como **15 passos feitos**; clicar nela mostra todos. Recolher ou
abrir o plano com o agent trabalhando vale para as outras conversas também (**Plano do agent aberto**, em Configurações → Conversa → Mensagens). O passo muda assim que o agent pede, mesmo que a chamada ainda espere um comando acabar. O plano sai do log da
tarefa, então vale também para conversas antigas.

O agent às vezes termina o trabalho sem marcar os passos. Por isso a faixa sai de cena sozinha:

| O que aconteceu | A faixa |
| --- | --- |
| Um turno acabou bem com passos abertos | Recolhe e mostra **Plano encerrado · 0 de 7 marcados**. O app não marca passo nenhum: ele só sabe o que o agent marcou. |
| O turno seguinte também acabou bem, sem o agent mexer no plano | Some. |
| O agent voltou a atualizar o plano | Aparece de novo, com o passo em andamento. |
| O turno falhou ou foi interrompido, há uma pergunta aberta para você, ou uma subtarefa ou um comando em segundo plano ainda roda | Continua como estava, porque o trabalho segue pendente. |
| O agent marcou todos os passos | Some quando o turno acaba. |

Para tirar a faixa antes disso, com a tarefa parada, use o **X** (**Dispensar plano**). Ele esconde só aquele plano, em qualquer
janela e também depois de recarregar, e o agent não fica sabendo. Um plano com algum passo novo aparece normalmente.

O daemon orienta as quatro CLIs a montar o plano quando o trabalho tem várias etapas; num pedido simples, ele não
aparece. Quem decide é o modelo, então um trabalho longo ainda pode ficar sem plano. Tarefa só leitura não recebe a
orientação. No Codex e no Antigravity ela vai no começo da conversa, então vale para as conversas novas. Manter o plano gasta algumas
chamadas a mais; `AV_AGENT_PLAN=0` desliga a orientação.

O Claude Code deixa a ferramenta de plano dele escondida, então recebe uma do agent-vision, sempre à mão
([Ferramentas MCP](../../referencia/mcp.md#plano-à-vista)); o passo final fecha sozinho quando o turno acaba bem. No Codex, o
daemon liga a da própria CLI (`AV_CLAUDE_PLAN_TOOLS` e `AV_AGENT_PLAN`, ver [Variáveis de ambiente](../../referencia/ambiente.md)).

## Imagens na resposta do agent

Uma imagem de fora (`https`) que o agent põe na resposta não carrega sozinha: no lugar dela fica o botão **Mostrar
imagem de exemplo.com**. Com o clique, o daemon baixa a imagem (só endereço público, sem credencial, até 10 MB) e
ela aparece na conversa, e um clique a abre no [visualizador](#visualizador-de-imagens). O app nunca fala com o servidor da imagem. Uma imagem com caminho
local aparece se estiver na pasta da tarefa ou na de anexos dela (`<dados>/attachments/<id>`); de outro lugar, como
`/tmp`, fica só o texto alternativo. A tarefa que fala com você já sabe disso: para mostrar uma imagem ou um GIF que
gerou, o agent copia o arquivo para a pasta de anexos. Um GIF aparece animado.

## Visualizador de imagens

Toda imagem do app abre no mesmo visualizador, que ocupa a janela inteira: as que você anexou, também antes de enviar, as que as
ferramentas devolveram, as da resposta do agent e as de um work item.

- **Passar de uma para outra:** as setas do teclado ou os botões. Numa conversa, a sequência junta as suas imagens e as dos agents, na
  ordem em que aparecem.
- **Zoom:** a roda do mouse aproxima no ponto em que está o ponteiro, e arrastar anda pela imagem. Um clique nela alterna entre caber na
  tela e o tamanho real. No teclado, `+`, `-` e `0`.
- **Copiar imagem** e **Salvar imagem…** ficam no alto, ao lado do nome do arquivo. A que veio da internet também tem **Abrir no navegador**.
- `Esc`, o **X** ou um clique fora da imagem fecham.

## Interfaces de ferramentas

Uma ferramenta de um [plugin](../plugins.md) ou de uma [conexão](../conexoes.md#interfaces-do-servidor) pode trazer uma interface
própria (um MCP App): o quadro do Excalidraw, a página aberta no [Navegador](../integracoes/navegador.md). Ela abre no painel do
plugin, que se atualiza sozinho, e a conversa mostra **uma linha** com o nome do item e quantas ações o agent fez nele naquela resposta:

- **no painel**: o item já está à vista;
- **Ver**: o painel está aberto em outro item. Ele não troca sozinho;
- **Abrir**: o painel está fechado. O botão do plugin na faixa ganha uma marca quando um agent mexe nele, até você o abrir.

A interface de uma conexão, ou de um plugin sem janela própria, não tem painel: ela aparece na conversa, logo abaixo da linha da
ferramenta, e você mexe ali mesmo. Em **Configurações → Conversa → Resultado das ferramentas**, **Interfaces de ferramentas** faz todas aparecerem assim
(**Interface inteira**) ou nenhuma (**Nada**, só a linha da ferramenta). Com a interface na conversa:

- **Uma por item.** Se o agent volta ao mesmo quadro, a conversa mostra a interface só na chamada mais recente. As anteriores
  viram a linha **Atualizado abaixo**. Enquanto você está mexendo numa interface, ela não sai do lugar: a chamada nova mostra
  **Aberto acima** até você sair dela. Um resultado que não diz de que item fala ganha uma interface por chamada.
- **Tela cheia** amplia a interface, e **Recarregar app** a abre de novo. Nas de um plugin com tela, **Abrir no painel lateral**
  leva para a janela dele, que continua aberta enquanto você segue a conversa.
- **Nada sai sem o seu clique.** Um texto que a interface propõe para a conversa aparece com **Inserir no rascunho**, **Copiar** e
  **Fechar**, e vai para o rascunho da conversa em que a interface está. Um link aparece com **Abrir link**, e só `https://` abre.
  A interface que pede a janela inteira espera **Permitir tela cheia**.

A interface roda isolada: sem rede, sem armazenamento e sem acesso ao app. Ela só chama ferramentas da fonte que a trouxe
([Segurança](../../conceitos/seguranca.md)).

## Resultado

O **Resultado** (ou o **Motivo** da falha) aparece em destaque no fim da conversa. Quando é a última
resposta do agent, essa própria mensagem vira o cartão, sem repetir o texto. **Ver resultado**, no
cabeçalho, rola até ele.

Os botões de copiar ao lado do id (em **Detalhes**) e no cartão **Resultado**/**Motivo** copiam o prompt e o
resultado.

## Detalhes

Os detalhes (agent, id, diretório, branch, issue, modelo, custo, tokens, subtarefas, etiquetas, critérios e notas)
ficam na aba **Detalhes** do painel à direita. Ela também tem as seções dos [detalhes do chat](chat.md#detalhes-da-conversa):
a barra do contexto, **Alterações**, **Servidores** e, quando há, **Em segundo plano**. **Ocultar detalhes** (ou o X do painel) fecha o painel para dar espaço à
conversa. Em telas estreitas o painel abre por cima da conversa; nas abas Linha do tempo, Comunicação e Resumo ele
fica mais largo.

Se o agent entrar em outra worktree no meio da conversa, o diretório e a branch mostrados aqui, no cabeçalho e embaixo do campo passam a ser
[os dela](../../conceitos/worktrees.md#worktree-aberta-pelo-agent).

A tela também mostra, quando for o caso: os **Critérios de aceite**, para quando a tarefa está
agendada, de quem ela depende (**Começar depois de**), quantas tentativas automáticas ainda restam e
por que ela ainda está **Na fila** (ver [Delegar tarefa](delegar.md#execução)).

Nos detalhes, **Vincular item** liga a tarefa já criada a um item da fonte do projeto, e dá para trocar ou
desvincular. Só a ligação muda: o texto do item não vai para o agent, nada é escrito na fonte e as subtarefas
existentes ficam como estão. Numa execução de item planejado, a origem vem do item e não muda por aqui.

**Encerrar**, no menu **Mais** (`⋯`), marca que você deu o assunto por encerrado, sem mudar o estado da tarefa. Encerrada, a tela troca o
selo **Concluída** por **Encerrada** e só oferece **Reabrir** e o menu **Mais**; o campo de mensagem sai até
reabrir. Uma mensagem por fora (CLI ou API) reabre sozinha. Com a tarefa rodando, **Encerrar quando terminar**
vale se ela acabar bem. Com a worktree aberta, mescle ou descarte antes. Com item vinculado, encerrar abre o
comentário do resultado para você revisar; nada é publicado sem confirmar. A pergunta não volta depois que você
comenta, e **Configurações → Trabalho → Planejamento e quadro → Comentar no item ao encerrar** a desliga. **Prévia**, no comentário, mostra
como ele vai sair: Markdown no GitHub, texto puro no Azure DevOps e onde a fonte não diz o formato.

A tarefa principal vinculada a um item aparece como **#número · título** (um nome dado por você vale mais;
**Nome da tarefa pelo item vinculado** desliga). Os detalhes também listam os itens de referência.

Os tokens de entrada (incluindo cache) e de saída são somados por tarefa e aparecem aqui; o custo e a
regra dele estão em [Custos e limites](../../conceitos/custos-e-limites.md). Com um modelo só, o bloco
**Tokens** traz também o cache, o modelo, os turnos e o custo que a CLI informou. Com vários (subagents
incluídos), **Tokens** mostra os totais e **Por modelo (N)**, recolhido, separa para cada modelo os tokens,
os turnos, o que veio e foi gravado no cache e o custo informado.

### Servidores MCP da CLI

A seção começa recolhida; expandir não pergunta nada. **Conferir** pergunta à CLI quais servidores MCP ela carregou e mostra primeiro os que não conectaram, com o motivo. É onde olhar
quando a CLI demora a abrir ou uma ferramenta some. Se a sessão estiver fechada, conferir a abre. Recolhida, a seção mostra quantos conectaram. O Oh My Pi não informa isso.

### Anotações

Em **Anotações** você guarda decisões e o que falta. Elas ficam no daemon, valem com a tarefa rodando
e não vão para o agent.

### Etiquetas

**Etiquetas** livres (`bug`, `sprint-12`, `refactor`) organizam o trabalho por tema ou sprint. Na tela
da tarefa, digite e tecle Enter (as que já existem aparecem como sugestão).

- Viram minúsculas, sem repetir, até 10 por tarefa e 32 caracteres cada, só com letras, números, `-`,
  `_` e `.`.
- Aparecem nos cartões do [quadro](quadro.md) e na lateral; clicar numa etiqueta do cartão filtra o
  quadro por ela.
- Reenviar uma tarefa leva as etiquetas junto.
- As [etiquetas automáticas](delegar.md#etiquetas-automáticas) são postas no envio.

### Fixar

O alfinete ao lado do estado **fixa** a tarefa ou o chat no topo da lista do projeto, na lateral.

## Menu Mais

As ações menos usadas da tarefa ou do chat ficam no menu **Mais**: **Editar e reenviar**, **Comparar**,
**Comentar na issue**, **Abrir no editor**, **Exportar** e **Excluir**. Cada uma aparece quando vale para a conversa. No
chat, **Virar tarefa** também fica ali.

- **Reenviar** manda a tarefa igual, como tarefa nova. **Editar e reenviar** e **Continuar em tarefa
  nova** abrem o Delegar preenchido (ver [Delegar tarefa](delegar.md#reaproveitar-uma-tarefa)).
- **Comparar** aparece numa tarefa que tem um reenvio ou outra tarefa com o mesmo prompt (ver
  [Comparar](tarefas.md#comparar)).
- **Comentar na issue** (ou **no work item**): ver [GitHub](../integracoes/github.md) e
  [Azure DevOps](../integracoes/azure-devops.md).
- **Excluir** apaga uma tarefa parada com a conversa dela (e a worktree, se houver).

### Abrir no editor

**Abrir no editor**, na tela da tarefa e na [visão do projeto](projeto.md), pede ao daemon que abra a
pasta (a worktree da tarefa, se ainda existir) no seu editor (`AV_EDITOR`, padrão `code`; ver
[Ambiente](../../referencia/ambiente.md)). Só pastas de tarefas e projetos cadastrados podem ser
abertas.

### Exportar

**Exportar** copia a conversa em Markdown (com as ferramentas ou só as mensagens) ou baixa o arquivo
`.md`, com agent, modelo, custo, branch e resultado no topo. **Exportar → Copiar link** copia o
endereço da tarefa.

### Abrir no terminal

**Abrir no terminal**, numa tarefa encerrada, abre a TUI interativa do agent no mesmo diretório,
retomando a conversa. Ver [Terminais](terminais.md).

## Revisar mudanças

Numa tarefa isolada numa worktree (ver [Delegar tarefa](delegar.md#isolar-numa-worktree)), **Revisar
mudanças** mostra o diff. Antes de escolher:

1. Veja se só mudaram os arquivos que você pediu.
2. Leia no [resultado](#resultado) o que o agent testou. Se ele não rodou uma conferência importante, peça na mesma conversa.
3. Se faltar algo, comente a linha do diff ou mande uma mensagem. O ajuste sai na mesma worktree.

Depois, escolha:

- **Mesclar:** leva o trabalho da worktree para a branch de partida escolhida no envio ou, sem escolha, para a atual do projeto. Se ela
  está aberta na pasta do projeto, a pasta é atualizada. Se
  houver conflito, ou se o projeto tiver mudanças locais nos mesmos arquivos, nada é alterado.
- **Descartar:** apaga a worktree e a branch. Excluir a tarefa faz o mesmo.

Como o merge é feito, quando ele é recusado e o que o diff mostra estão em
[Worktrees](../../conceitos/worktrees.md#revisar-mesclar-e-descartar).

Ainda em **Revisar mudanças**, passe o mouse (ou o foco) numa linha do diff e use o botão de
comentário para anotar o que o agent deve mudar ali. Os comentários ficam embaixo das linhas, e
**Enviar N comentários ao agent** manda tudo numa mensagem só (arquivo, linha, o código citado e o
comentário), continuando a conversa da tarefa na mesma worktree.

Depois de mesclar ou descartar, a conversa não pode ser retomada; reenvie como tarefa nova.

### Pull request

Na seção **Ambiente** dos detalhes, o app procura PRs abertos na branch da worktree e na branch que
o agent-vision usaria para publicar. Se o agent já abriu um PR, confira o link e escolha **Vincular #42**
para acompanhar o PR de número 42. Para outra branch, use **Vincular um pull request existente** e
informe o número ou a URL. As duas branches precisam estar no mesmo repositório da tarefa.
O vínculo também pode substituir um PR fechado. Vincular não publica mudanças.

Se a consulta não encontrar um PR e a tarefa ainda não tiver vínculo, **Abrir pull request** mostra o
título e a descrição para você revisar e editar. Ao confirmar, o app publica o que a tarefa mudou numa branch nova e abre
o PR com esse texto, com a worktree ainda aberta. O daemon repete a consulta antes de criar o PR. Depois disso o bloco mostra o PR com o
mesmo resumo de [**PRs e issues**](#prs-e-issues-da-conversa) (o que falta para mesclar, se entrou com o CI passando, os checks que falharam e o tamanho), com **Enviar falhas do CI ao agent** (continua a conversa com o que falhou), **Atualizar pull
request** (publica a correção, sem mexer no título nem na descrição), **Editar título e descrição** e **Consultar o pull request agora**. As mesmas ações estão no menu da tarefa.
**Editar título e descrição** parte do texto que está no serviço, inclusive o que outra pessoa editou lá, e **Usar o
resultado atual da tarefa** troca a descrição pela resposta mais recente do agent. Se o texto mudar no serviço enquanto
você edita, nada é gravado, e você pode carregar o atual. A ação só aparece no provedor que permite a edição, como o GitHub e o Azure DevOps.

O título e a descrição saem da mudança, e não do seu pedido: veja [de onde vem o
texto](../../conceitos/worktrees.md#o-texto-do-pull-request). Como a publicação é feita e quando ela é recusada estão em
[Worktrees](../../conceitos/worktrees.md#abrir-um-pull-request).

### PRs e issues da conversa

A seção **PRs e issues** dos detalhes reúne os pull requests e as issues ligados à tarefa ou ao chat, de qualquer
repositório. No fim de cada turno, o agent-vision vincula sozinho:

- o que o agent criou, com um comando que o provedor declara (`gh pr create`, `gh issue create`) ou por um servidor MCP;
- o que você citou numa mensagem, pelo endereço completo (`#123` sozinho não conta);
- as issues que um PR criado na conversa fecha.

Cada linha mostra o número, o título, o estado e o repositório; clique para abrir no navegador. Num PR aberto, ela também diz o que
falta para mesclar: conflito com a branch de destino, o CI (com os checks que falharam, cada um com o seu link) e a revisão. Num PR mesclado, ela diz se ele entrou com o
CI passando, falhando ou ainda rodando, com os mesmos links; vale o CI do último commit do PR, e não o da branch de destino. Todo PR mostra ainda o tamanho, em linhas e arquivos. O que o
provedor não informa fica de fora. Passe o mouse no título para ver o repositório completo e o motivo do vínculo. O estado vem do
[provedor](../../referencia/provedores.md) e se atualiza de tempos em tempos enquanto o PR ou a issue está em aberto, ou até o CI de um PR mesclado terminar. As
issues são relidas menos vezes que os PRs, e tudo fica mais espaçado [sem ninguém usando o app](../../referencia/ambiente.md). **Consultar agora** atualiza na hora.

Use o **X** para tirar um da conversa: ele não volta sozinho. **Vincular outro** inclui um pelo endereço. A seção só aparece quando
há algum vínculo, só lê do provedor e não muda o item de origem. O PR da worktree continua em **Ambiente**.

Para desligar a detecção, use `AV_CONVERSATION_LINKS=0` ([Ambiente](../../referencia/ambiente.md)).

## Tarefa em outra máquina

A conversa de uma tarefa que roda em [outra máquina](../outras-maquinas.md) abre pela barra lateral, no grupo com o nome da máquina, ou
por [Todas as tarefas](tarefas.md#todas-as-tarefas). O cabeçalho diz a máquina, o projeto e a hora da última confirmação. O que se lê é uma cópia guardada aqui,
que continua à vista com a máquina desligada. Se ela é um [passo de workflow](workflows.md#rodar-um-passo-em-outra-máquina), o selo do cabeçalho volta para a execução.

| Estado | O que quer dizer | O que fazer |
| --- | --- | --- |
| **Aguardando a máquina** | ainda não saiu daqui | nada: sai quando ela voltar. **Cancelar** a retira |
| **Enviada, aguardando a resposta** | saiu, e a máquina não respondeu ainda | nada: a pergunta se repete sem criar outra tarefa |
| **Recusada** | a máquina não aceitou | leia o motivo, ajuste lá e mande outra |
| **Cancelada** | foi cancelada aqui antes de a máquina aceitar, ou enviada de novo | nada: o motivo aparece no alto da conversa |
| **Não sabemos se chegou** | a resposta se perdeu, e a máquina mudou desde então | **Enviar de novo** (pode rodar duas vezes), que abre a tarefa nova, ou **Encerrar sem enviar**. Com a máquina removida, só encerrar |
| **Sem contato desde…** | a máquina sumiu; a tarefa pode ter andado | espere ela voltar: o que faltou chega sozinho |
| **Projeto não liberado…** | a máquina deixou de liberar o projeto e não mostra mais a tarefa; o que está aqui é da hora indicada | libere-o lá: a conversa volta a andar sozinha |

- **Mensagens e respostas** saem na hora com a máquina em contato. Sem ela, esperam acima do campo, cada uma com **Retirar**. A que a máquina
  recusar fica ali com o motivo, para tentar de novo ou dispensar. **Cancelar** também espera.
- **A mensagem mandada com o agent trabalhando** fica em **Na fila de** e o nome da máquina, acima do campo, até entrar na conversa. Daqui não dá para
  tirá-la nem mudar a ordem: isso se faz na máquina.
- **Se a resposta a um pedido se perder** (a ligação caiu ou a máquina demorou demais), repita-o: enquanto o app estiver aberto, o mesmo pedido não é
  feito duas vezes, nem **Mesclar** ou **Publicar PR**.
- **Revisar mudanças**, **Mesclar**, **Descartar**, **Publicar PR** e responder a um pedido de permissão precisam da máquina em contato.
- O que o projeto não liberou lá fica desabilitado, com o motivo no campo ou ao passar o mouse.
- **Apagar** apaga aqui e na máquina. Sem contato, a tarefa continua na lista com **Será apagada quando** ela voltar, e sai com a confirmação.
  Até lá, o rascunho fica, e **Retirar** desiste. Com a worktree ainda aberta, a máquina precisa liberar **mesclar e descartar** no projeto. Marque
  **Apagar só a cópia daqui** para deixar a tarefa lá; isso sempre pode.
- Se a máquina for [removida](../outras-maquinas.md#remover), a cópia fica só para ler.

Os anexos, as imagens, os arquivos e o terminal ficam na máquina: abra o agent-vision de lá para vê-los. Nessas conversas também
não dá para ramificar, chamar bots nem trocar de modelo.

## Falhas

Quando uma tarefa falha, o daemon lê os erros da CLI e marca a causa provável (`Task.failure`: limite
de uso, login, rede, contexto ou tempo máximo). A tela da tarefa explica e oferece a ação:

| Causa | Ação oferecida |
| --- | --- |
| limite de uso | **Reenviar** ou [**Continuar com outro agent**](sessoes.md#continuar-com-outro-agent) |
| rede | **Reenviar** |
| login | **Fazer login**, que abre um terminal com o comando da CLI já na conta da tarefa (também dá para copiar), e depois **Reenviar** |
| contexto acabou | **Nova tarefa com resumo** |
| tempo máximo | **Editar e reenviar** (reenviar igual repetiria o mesmo limite) |

Se a resposta falhou e um comando em segundo plano ainda segura a conversa, o aviso já aparece, sem **Reenviar**: a tarefa só termina com o fim do comando.

A causa também aparece no cartão do quadro, na lateral, na tela Tarefas, na comparação, na notificação, no webhook e na CLI (`av ps`,
`av show`, `av wait`). **Sua atenção**, no Início, e [**Aguardando você**](README.md#aguardando-você) trazem os mesmos botões, e o
`av doctor` lista as falhas sem reenvio com o que resolve cada uma.

### Continuar quando o limite renovar

Com **Continuar quando o limite do plano renovar** ligado ([Ajudas ao agent](../../referencia/configuracoes-do-app.md#ajudas-ao-agent), desligado por
padrão), a conversa que parou no limite do plano continua sozinha, na mesma sessão. O aviso da falha mostra a hora, como **Esta conversa
continua sozinha às 14:32**, e **Cancelar** desmarca. Mandar uma mensagem, reenviar, concluir a
tarefa ou voltar a uma mensagem anterior também desmarca.

Com a opção desligada, **Continuar quando renovar**, no mesmo aviso, pede a volta só para aquela conversa, uma vez. Se a hora da renovação não
é conhecida, ou se o limite já renovou, o aviso diz isso e nada é marcado.

Um comando em segundo plano não atrasa a volta: na hora, o agent continua e o comando segue rodando. No Antigravity, a hora só é lida quando o
comando acaba.

Ela só é marcada quando a CLI diz a hora em que o limite renova, e continua até três vezes seguidas sem uma mensagem sua. Não vale para
subtarefas, para o que um terminal delegou nem para uma tarefa que ainda tem tentativas automáticas.

### Interrompida

Uma tarefa que rodava quando o daemon parou fica como falha **interrompida** (`Task.interrupted`). Se a
CLI já tinha aberto a sessão, a tela da tarefa oferece **Continuar de onde parou**, que retoma a mesma
sessão com uma mensagem pedindo para seguir.

## Começar agora

**Começar agora**, na tela de uma tarefa que espera (horário, tarefa anterior, projeto pausado ou vaga
na fila), abre a CLI já, fora da fila. O mesmo vale para `av start <id>`.

A execução de um [item planejado](planejamento.md) que espera o aceite das dependências diz isso no motivo
da espera e não pode ser adiantada: ela começa quando os itens de que depende forem aceitos.
