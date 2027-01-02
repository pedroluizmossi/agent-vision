---
id: configuracoes
title: Preferências do app
title_en: App preferences
category: settings
order: 5
icon: Settings
keywords: [configurações, settings]
---

# Configurações do app

Todas as opções da janela **Configurações** (ícone de engrenagem no cabeçalho), aba por aba, com o valor
padrão. O daemon guarda as preferências, iguais no app instalado e no navegador, e cada janela tem uma cópia
(`av.settings` no `localStorage`) para abrir e funcionar com ele parado. As opções marcadas **(daemon)** são
configurações do próprio daemon e valem para qualquer cliente. As regras estão na
[ADR 0127](../contribuir/decisoes/0127-preferencias-no-daemon.md).

- As preferências do app valem e são gravadas na hora, sem botão de salvar.
- A lateral reúne as opções em nove áreas: **CLIs**, **Conversa**, **Trabalho**, **Ferramentas**, **Aparência**, **App**, **Extensões**, **Segurança** e **Sistema**. Cada área abre as suas páginas logo abaixo (como **Aparência → Tipografia** ou **App → Notificações**). Arraste o canto inferior direito para redimensionar a janela: com menos largura, a lista vira uma faixa de ícones com abas de tópico no alto e, na janela estreita, cada página ocupa a janela inteira, com **Voltar** para a lista. A prévia em **Aparência** e em **Conversa** acompanha o tema, as fontes e o rosto da CLI padrão.
- Cada página junta as opções em blocos, com ícone e nome. Com dois ou mais, os **atalhos** no alto mostram quantas opções cada bloco tem agora e levam até ele; o alto fica à vista enquanto a página rola.
- **Modificadas** mostra a contagem na lateral e reúne as preferências restauráveis que diferem do padrão, marcadas por uma faixa, com **Restaurar tudo** no alto.
- Uma opção diferente do padrão mostra o botão de restaurar (↺) ao lado do rótulo; **Restaurar padrões da seção** volta todas as do tópico aberto aos valores desta página. O idioma fica de fora, e nenhum dos dois mexe nas opções do daemon.
- **CLIs** tem uma página para cada uma, com tudo que é só dela ([Página da CLI](#página-da-cli)). A tela [Agents](../guias/app/bots.md#agents) é outra coisa: os presets que você monta sobre uma CLI.
- **Buscar nas configurações**, no alto da janela (atalho `/`), acha opções de todas as áreas pelo nome, pela descrição, pelos valores e pelos títulos das páginas e blocos, sem diferenciar acentos. Também reconhece sinônimos, como “avatares” para os rostos. Antes das opções, **Ir para** lista as páginas e os blocos com esse nome: “microfone” leva à página **Voz**. Edite a preferência ali mesmo ou abra o painel no trecho destacado. Com texto digitado, a [paleta de comandos](../guias/app/atalhos-e-paleta.md) também lista as opções, pelo nome, pela descrição e pelos sinônimos de cada uma, e abre o tópico com a opção marcada.
- As opções **(daemon)** são gravadas no banco do daemon pelo botão de salvar do próprio bloco
  (**Salvar integrações**, **Salvar regras**...), porque o daemon pode recusar.
- O comportamento do daemon (caminhos, limites, binários) não se configura aqui: são as variáveis
  `AV_*` de [Ambiente](ambiente.md), mostradas na aba **Sistema** e, as de um agent só, na página dele.

As opções que dependem de outra preferência somem da seção enquanto ela está desligada. A busca
continua encontrando essas opções. Ao reativar a preferência, o app recupera as escolhas anteriores.

## Compartilhado ou local

Quase tudo é **compartilhado**: vale no app instalado e no navegador, e uma mudança aparece nas outras janelas
na hora. Um campo novo é compartilhado por padrão; só fica de fora quando entra numa das duas listas de
`app/src/lib/user-settings.ts`:

| Campos | Onde | Por quê |
| --- | --- | --- |
| `detailsOpen`, `planOpen` | Local (`LOCAL_KEYS`) | Abertura de painéis da conversa: mudam com um clique na tela. |
| `detailWidth`, `subtaskWidth` | Local (`LOCAL_KEYS`) | Largura de painéis da conversa: depende do tamanho da janela. |
| `terminalGpu` | Local (`LOCAL_KEYS`) | Contorna um problema de desenho daquele navegador ou do CEF. |
| `agent`, `defaultModels`, `claudeAccount` | Daemon (`RUN_KEYS`) | Padrões de execução ([0065](../contribuir/decisoes/0065-escolha-de-execucao.md)); ficam à parte, com as regras deles. |

O lugar dos ícones das faixas, de janelas de ferramentas e de telas de plugin (`stripePlaces`), também é
compartilhado, sem controle nesta janela: muda-se arrastando o ícone. O que está aberto é de cada janela.

Um campo local só muda na janela em que você mexeu. Outra aba do mesmo endereço o pega na próxima abertura.

**Com o daemon parado**, uma mudança vale na hora nesta janela e chega ao daemon e às outras quando ele volta.
Trocar ou excluir a foto de fundo pede o daemon. Se ele não conseguir gravar, o app avisa uma vez e tenta de
novo.

## CLIs

A seção abre com a lista das CLIs, a versão de cada uma e qual é a padrão. Clique em uma, ou no nome dela abaixo de
**CLIs** na lateral, para abrir a [página da CLI](#página-da-cli). **Definir padrão**, em cada linha, troca a CLI padrão. Abaixo fica o que vale para todos:

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **CLI padrão** (daemon) | Claude Code, Codex, Oh My Pi, Antigravity | Claude Code | agent de quem não escolheu nenhum: Delegar, chats, bots e agendamentos, quando nem o preset nem o projeto dizem |
| **Níveis de modelo** (daemon) | CLI, modelo e esforço do Leve, do Médio e do Forte | Claude Code com `haiku`, `sonnet` e `opus` | quem atende cada nível quando um agent delega ([Níveis de modelo](../guias/niveis-de-modelo.md)) |

### Página da CLI

Tudo que é de uma CLI só. Cada página mostra apenas o que aquela CLI tem: contas e Code Mode, por exemplo, só
aparecem no Claude Code. O limite na barra do contexto da conversa (**Mudar**) abre esta página sozinha, numa janela menor;
**Todas as configurações** mostra o resto.

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Modelo padrão** (daemon) | o id de `av models` | vazio (padrão da CLI) | modelo de todo envio que não diz qual e não usa preset, também de bots, workflows e do `av run` |
| **Modelos bloqueados** (daemon) | modelos do catálogo da CLI | nenhum | nenhuma tarefa nova pode pedir um deles, venha do app, do `av`, do MCP ou de um bot; as que já existem seguem rodando. Cada bloqueado aparece com um botão para desbloquear |
| **Compactação da conversa** (daemon) | Herdar da CLI ou um limite em tokens | Herdar da CLI | até onde a conversa cresce antes de a CLI a resumir; vale para todos os projetos e chats ([Limite de compactação](../guias/app/tarefa.md#limite-de-compactação)) |
| **Abrir conversas novas em Code Mode** (daemon) | Ligado, Desligado | Desligado | experimental, só no Claude Code: as sessões novas do Claude Code nascem em Code Mode; as que já existem continuam no modo delas ([Code Mode](../guias/app/terminais.md#code-mode-do-claude-code)) |
| **Conta das tarefas novas** (daemon) | a principal, ou uma das outras contas | a principal | a conta do Claude Code de todo envio que não diz qual; um projeto pode ter a dele ([regra](../guias/app/contas.md#com-que-conta-uma-tarefa-roda)). Só se escolhe com mais de uma conta |
| **Rosto** | um logotipo, uma arte, um ícone ou uma imagem | ícone oficial da CLI | **Usar o padrão** restaura o ícone oficial da CLI. Bots e presets mantêm seus avatares. O logotipo do Google Antigravity também está disponível na galeria |

- **Contas** (daemon, só no Claude Code): **Achar as pastas sozinho** (ligado por padrão), a lista de contas com **Apelido** e
  **Tirar**, o statusline de cada conta (**Mostrar o uso desta conta** / **Parar de repassar**) e o prazo do cache. Ver
  [Contas do Claude Code](../guias/app/contas.md) e [Statusline](../guias/statusline.md).
- **Ligação com o agent-vision**: fica no alto da página e diz, para cada conta, se a CLI pode usar o agent-vision no terminal. Sem a
  ligação, com ela quebrada ou com a skill ausente ou antiga, a linha vira um alerta com o botão que resolve, e a lista **Suas CLIs**
  mostra o mesmo aviso. **Detalhes** traz o MCP, a skill e os eventos de sessão, um a um. A aba **Conexões** mostra os de todas.
- **Instalação** (só leitura): fica numa linha, com a versão. Quando a CLI falta ou não responde, abre sozinha e sobe para o alto da página. Traz a
  origem (`AV_*_BIN` ou o nome padrão no PATH), o caminho pedido, o encontrado, **Verificar ... novamente**, **Como instalar** quando ela falta
  e o que o ambiente define só para esse agent: o resumo do raciocínio (Claude Code e Codex), o plano e as pastas das
  contas (Claude Code).

## Conversa

### Mensagens

**Escrever**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Mensagem com o agent trabalhando** | Entra no turno, Espera na fila | Entra no turno | se a [mensagem mandada no meio do trabalho](../guias/app/tarefa.md#campo-da-conversa) é lida depois da etapa atual ou só quando o turno acaba |
| **Barra ao selecionar texto** | Ligado, Desligado | Ligado | selecionar um texto da conversa mostra **Copiar**, **Citar** e **Perguntar em paralelo** ao lado dele; desligada, [as mesmas ações](../guias/app/tarefa.md#achar-um-ponto-da-conversa) continuam no botão direito |

**Ler**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Detalhe da conversa** | Normal, Pensamento, Detalhado | Pensamento | o que a conversa mostra: respostas e ferramentas; mais o raciocínio do modelo; ou também as linhas técnicas da CLI. O cabeçalho da conversa muda a mesma opção |
| **Índice da conversa** | Automático, Só os traços, Desligado | Só os traços | a [lista de pedidos, turnos e subtarefas](../guias/app/tarefa.md#achar-um-ponto-da-conversa) ao lado da conversa; em Automático, a lista fica aberta e vira traços quando falta espaço |
| **Marcar o que é novo** | Ligado, Desligado | Ligado | a linha “Novo desde que você saiu” e o [botão que leva até ela](../guias/app/tarefa.md#achar-um-ponto-da-conversa), quando a conversa continua com ela fechada ou com a janela escondida |
| **Plano do agent aberto** | Ligado, Desligado | Ligado | se os passos do [plano](../guias/app/tarefa.md#plano-do-agent) aparecem enquanto o agent trabalha; recolher ou abrir o plano numa conversa muda esta opção |
| **Abrir subtarefa do índice** | Ao lado, Na tela inteira | Ao lado | onde abre a subtarefa clicada no índice; restaurar o padrão volta também a largura do painel |

### Voz

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Ditado por voz** | Ligado, Desligado | Desligado | o microfone que [dita a mensagem](../guias/app/tarefa.md#ditar-uma-mensagem) no campo da conversa |
| **Modelo do ditado** | Neste computador (TinyASR) e os modelos dos plugins ligados | Neste computador (TinyASR) | quem [reconhece a fala](../guias/app/tarefa.md#escolher-o-modelo) |
| **Idioma do ditado** | Português, Inglês, Espanhol, Italiano, Automático | Português | o idioma reconhecido; **Automático** o descobre pela fala; no TinyASR, baixa um modelo a mais |
| **Limpar o ditado** | Ligado, Desligado | Desligado | tira hesitações e palavras repetidas do texto ditado |

### Resultado das ferramentas

**Chamadas e diffs**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Ferramentas na conversa** | Fechadas, Abertas durante o trabalho, Abertas | Fechadas | como os blocos de chamadas de ferramenta da [conversa](../guias/app/tarefa.md#conversa-linha-do-tempo-e-comunicação) começam. **Abertas durante o trabalho** abre só o bloco do trabalho atual, enquanto a tarefa roda |
| **Saída do comando ao vivo** | Ligado, Desligado | Ligado | a última linha que um comando demorado escreveu, na [linha acima do campo](../guias/app/tarefa.md#campo-da-conversa) |
| **Edições do agent** | No bloco, Na conversa, Dentro da ferramenta | No bloco | onde ficam os diffs das edições e dos arquivos novos: no bloco de ferramentas, um arquivo por linha com as edições somadas; na conversa, uma linha recolhida por edição, à vista com o bloco fechado; ou só com a ferramenta aberta |

**Imagens e apps**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Imagens das ferramentas** | Na conversa, Dentro da ferramenta | Na conversa | onde ficam as imagens que uma ferramenta devolve: abaixo dela, à vista mesmo com o bloco fechado, ou só com a ferramenta aberta |
| **Tamanho das imagens** | Pequenas, Grandes | Pequenas | a altura das imagens que aparecem juntas: até 160 px, para caber lado a lado, ou até 288 px, como uma imagem sozinha |
| **Interfaces de ferramentas** | Uma linha, Interface inteira, Nada | Uma linha | o que a conversa mostra quando um agent usa uma ferramenta com [interface própria](../guias/app/tarefa.md#interfaces-de-ferramentas). Quem tinha desligado **Mostrar interfaces de MCP Apps** fica com **Nada** |

### Ajudas e mascotes

**Ajudas do agent**

**Deixar os agents montarem painéis** **(daemon)**, ligado: o agent pode responder com gráficos, tabelas e formulários. Vale
para todo o sistema, nas tarefas e conversas novas. Veja [Painéis montados pelo agent](paineis.md).

#### Ajudas ao agent

Guardadas pelo daemon, valem para todo o sistema.

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Avisar o agent do que mudou em volta da conversa** | Ligado, Desligado | Ligado | junta à sua mensagem os [avisos ao agent](../guias/app/tarefa.md#avisos-ao-agent): pull request mesclado, outra branch, outra tarefa na pasta, turno cortado e servidor MCP que não abriu |
| **Deixar o agent sugerir tarefas** | Ligado, Desligado | Ligado | mostra as [tarefas que ele sugere](../guias/app/tarefa.md#sugestões-do-agent) num cartão da conversa |
| **Fechar o trabalho com resumo e próximos passos** | Ligado, Desligado | Ligado | o [cartão do fim do trabalho](../guias/app/tarefa.md#resumo-e-próximos-passos) |
| **Continuar quando o limite do plano renovar** | Ligado, Desligado | Desligado | a conversa parada no limite [continua sozinha](../guias/app/tarefa.md#continuar-quando-o-limite-renovar) e gasta do plano sem perguntar na hora |

Uma sessão que já está aberta fica com as ferramentas que recebeu ao abrir. Nela, a mudança nas sugestões e no resumo aparece quando a CLI
reabrir. Desligar a última opção desmarca as conversas que iam continuar.

#### Mascotes

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Companheiro no campo da conversa** | Desligado, Um por CLI, Sortear, Coruja ou um mascote da [Loja](../guias/app/loja.md) | Desligado | um [mascote em cima do campo](../guias/app/tarefa.md#companheiro-no-campo) que mostra o que o agent faz |
| **Quem entra no sorteio** | a coruja e cada mascote instalado (qualquer combinação) | todos | quem pode aparecer em **Sortear**. Com todos marcados, o próximo que você instalar entra sozinho |
| **Trocar de mascote** | A cada conversa, A cada resposta | A cada conversa | quando o **Sortear** escolhe outro. O sorteio pode repetir o mesmo |
| **Mascote de cada CLI** | Coruja ou um mascote da Loja, para cada CLI | Coruja | quem aparece em **Um por CLI** e, com o companheiro desligado, no [Mundo](../guias/app/ao-vivo.md) |

### Painel de detalhes

Em **Configurações → Conversa → Painel de detalhes**, escolha o que aparece à direita no chat, na tarefa e na sessão local.
O botão **Personalizar painel** no cabeçalho também dá acesso aos layouts, à ordem, à visibilidade, à largura e à densidade.
Arraste pela alça ou use as setas ao lado de cada seção. Só aparecem as seções disponíveis naquela conversa.

| Layout | Seções |
| --- | --- |
| Essencial | Ambiente, PRs e issues e Contexto e custo |
| Desenvolvimento | Essencial mais Alterações, Servidores, Subagentes, Em segundo plano e Anotações |
| Monitoramento | Essencial mais Servidores, Árvore de delegação, Subagentes, Em segundo plano, Ferramentas e Servidores MCP da CLI |
| Completo (padrão) | Todas |

Aplicar um layout restaura a ordem e a expansão iniciais das seções. Depois, você pode ajustá-las individualmente.
**Restaurar painel** volta todas as preferências desse bloco aos padrões.

- **Largura** começa em 352 px e aceita de 280 a 640 px, respeitando o espaço disponível. Em telas largas,
  arraste a borda esquerda ou foque nela e use as setas esquerda e direita.
- **Densidade** segue o aplicativo ou pode ser compacta ou confortável. A redução de animações do app também vale aqui.
  É possível reduzir só as do painel.
- **Visibilidade** começa com o painel aberto no chat. O botão da conversa atualiza a mesma preferência.
  O app lembra as seções recolhidas por padrão. A expansão automática de Alterações ao editar vem desligada.
- **Identidade e consumo** mostram o agent, a barra de contexto quando há limite conhecido e os tokens detalhados.
  O identificador técnico do modelo e o caminho completo ficam ocultos por padrão.
- **Servidores** mostra os ativos primeiro e inclui os parados. As duas escolhas são independentes.

## Trabalho

### Delegação

As preferências antes reunidas em Tarefas agora têm seções próprias. Você pode alterar os padrões
de cada tarefa ao delegar. No modelo padrão, na página de cada CLI, abra as sugestões para consultar o catálogo da CLI
ou digite um id.

**Padrões da tarefa**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Autonomia padrão** | Somente leitura, Total | Total | com o que o Delegar e os chats novos do painel começam (o padrão do projeto vale mais) ([Autonomia](autonomia.md)) |
| **Modo padrão do Delegar** | Nenhum (os seus padrões), Direto, Com revisão, Coordenado | Nenhum | o [modo](../guias/app/delegar.md) que o Delegar já deixa escolhido; projeto com preset ou worktree próprios fica com os dele |
| **Isolar as tarefas numa worktree** | Ligado, Desligado | Desligado | o Delegar começa com a tarefa numa branch e numa cópia próprias (só em repositório git com commit); a chave no Delegar muda só aquele pedido |
| **Começar as conversas numa worktree** | Ligado, Desligado | Desligado | a [conversa nova](../guias/app/chat.md#onde-começa) começa isolada; o padrão do projeto vale mais, e a escolha embaixo do campo muda só aquela conversa |
| **Tempo máximo padrão** | Sem limite, 15 min, 30 min, 1 h, 2 h | Sem limite | cada turno de uma tarefa nova para depois desse tempo e a tarefa falha |

**Janela Delegar**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Abrir o Delegar com as Opções expandidas** | Ligado, Desligado | Desligado | mostra logo agent, modelo, execução e limites, em vez de só o resumo |
| **Avisar de pedido repetido no Delegar** | Ligado, Desligado | Ligado | aponta uma tarefa parecida do mesmo projeto na fila, rodando ou concluída nas últimas 24 h |
| **Avisar no Delegar quando as tarefas param com o app** | Ligado, Desligado | Ligado | com o [daemon embutido](../comecar/daemon-e-app.md#daemon-embutido-no-app), o Delegar lembra que fechar o app para as tarefas |

**Para todo agent**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Copiar os arquivos do .worktreeinclude para as worktrees** | Ligado, Desligado | Ligado | as tarefas isoladas novas recebem os [arquivos ignorados que o projeto lista](../conceitos/worktrees.md#arquivos-que-o-git-ignora); fica no daemon |
| **Preferências para os agents** **(daemon)** | até 20 frases de até 300 caracteres | nenhuma | vão nas instruções de toda tarefa nova, de qualquer agent ([Delegar](../guias/app/delegar.md#preferências-para-os-agents)) |

### Planejamento e quadro

**Quadro**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Mostrar custo da árvore nos cartões** | Ligado, Desligado | Ligado | custo da árvore de delegação e barra de progresso no cartão de quem delegou ([Quadro](../guias/app/quadro.md#subtarefas)) |
| **Subtarefas como cartões no quadro** | Ligado, Desligado | Desligado | cada subtarefa ganha cartão próprio; desligado, ficam resumidas no cartão da mãe |
| **Painel da sprint no quadro** | Ligado, Desligado | Desligado | o board da fonte, só leitura, embaixo da visão Trabalho ([Quadro](../guias/app/quadro.md#painel-da-sprint)) |

**Itens**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Comentar no item ao encerrar** | Perguntar, Nunca | Perguntar | abre o comentário ao encerrar uma tarefa vinculada, se você ainda não comentou |
| **Nome da tarefa pelo item vinculado** | Ligado, Desligado | Ligado | mostra o número e o título do item em vez do pedido |

**Onde o trabalho aparece**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Item planejado na tela da tarefa** | Épico › feature › tarefa, Feature › tarefa, Esconder | Épico › feature › tarefa | o caminho do item planejado acima do título da execução ([Planejamento](../guias/app/planejamento.md)) |
| **Feature nos cartões** | Ligado, Desligado | Ligado | os cartões do quadro e do Ao vivo mostram a feature da execução |
| **Itens planejados na paleta** | Ligado, Desligado | Ligado | a paleta de comandos acha épicos, features e tarefas planejadas |
| **Gasto por item planejado** | Ligado, Desligado | Ligado | a tela Uso mostra o gasto de cada épico, feature e tarefa planejada no período |

**Etiquetas**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Etiquetas automáticas** **(daemon)** | regras com etiqueta, **Prompt contém**, **Projeto**, **Agent** | nenhuma | etiquetam as tarefas no envio, até 50 regras, gravadas com **Salvar regras** ([Delegar](../guias/app/delegar.md#etiquetas-automáticas)) |

### Acompanhamento

**Tarefa parada e limites**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Avisar de tarefa parada** | Desligado, 5, 10, 20, 30 min | 10 min | aviso "sem atividade há N min" numa tarefa rodando sem evento novo por esse tempo |
| **Avisar dos limites do plano** | Só quando atingir, 50%, 70%, 80%, 90% | 80% | o Delegar avisa quando o agent já usou essa parte de uma janela do plano; o limite atingido sempre aparece |

**Ao vivo**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Visual do Mundo e do companheiro** | Ilha, Pixel art ou um da [Loja](../guias/app/loja.md) | Ilha | a arte do [Mundo](../guias/app/ao-vivo.md#mundo), no Ao vivo, e do [companheiro no campo](../guias/app/tarefa.md#companheiro-no-campo); o controle no canto dele muda a mesma opção |
| **Janela de sessão ativa no Ao vivo** | 1, 2, 5, 10, 15, 30, 60 min | 5 min | o [mural ao vivo](../guias/app/ao-vivo.md) mostra as sessões cujo histórico mudou dentro desse tempo e as que encerraram por hook na mesma janela. Sessões em execução ou aguardando prompt seguem a validade do [hook de sessão](../guias/app/ao-vivo.md#estado-das-sessões-do-terminal) |

**Entre agents**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Mensagens pendentes entre agents** | 1, 3, 7, 30 dias | 7 dias | até quantos dias atrás a visão geral procura mensagens entre agents que falharam ou não chegaram |
| **Mostrar mensagens inferidas** | Ligado, Desligado | Ligado | na aba **Comunicação**, mensagens ligadas por texto e horário parecidos, sem a chave da CLI |

## Ferramentas

### Terminal

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Contar ao agent o resultado dos comandos** | Não contar, Até 4.000, 16.000 ou 64.000 caracteres | Até 16.000 caracteres | [manda](../guias/app/terminais.md#o-agent-recebe-o-resultado) o código de saída e a saída do que você executou pela conversa |
| **Quando mandar o resultado** | Assim que terminar, Com a próxima mensagem | Assim que terminar | assim que o comando termina, o agent continua sem outra mensagem sua; ou o resultado espera você no campo da mensagem |
| **Abrir o terminal ao executar um comando** | Ligado, Desligado | Desligado | todo [comando executado pela conversa](../guias/app/terminais.md#executar-um-comando-da-conversa) mostra o terminal; desligado, só o que pede uma senha ou ocupa a tela toda |
| **Terminal ocupa a área inteira** | Ligado, Desligado | Desligado | sem margem nem cantos arredondados no terminal |
| **Desenhar o terminal pela GPU** | Ligado, Desligado | Ligado | desenha o terminal por WebGL; desligue se o texto sumir ou piscar, e ele passa a usar o desenho do navegador |

### Editor

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Painel de arquivos ao abrir uma tarefa** | Aberto, Fechado | Fechado | se o painel de arquivos começa aberto ao lado da conversa ([Arquivos da tarefa](../guias/arquivos-da-tarefa.md)) |
| **Editor e conversa** | Empilhados, Lado a lado | Lado a lado | como um arquivo aberto divide a tela com a conversa; lado a lado vira empilhado em janela estreita |
| **Abrir arquivos prontos para editar** | Ligado, Desligado | Desligado | dispensa o botão **Editar**; nada é gravado até você salvar ([Editar um arquivo](../guias/arquivos-da-tarefa.md#editar-um-arquivo)) |
| **Abrir Markdown formatado** | Ligado, Desligado | Ligado | um arquivo `.md` abre como página, e não o código dele ([Ver um Markdown formatado](../guias/arquivos-da-tarefa.md#ver-um-markdown-formatado)) |
| **Linguagem por nome de arquivo** | `nome: linguagem`, separados por vírgula | vazio | que linguagem colore cada arquivo, antes da detecção automática, como o `files.associations` do VS Code. Exemplo: `*.inc: php, Jenkinsfile: java` |

### Serviços

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Colorir os logs dos serviços** | Ligado, Desligado | Ligado | nível, logger e stack trace em cores na janela Serviços ([Serviços](../guias/servicos.md)) |
| **Logs dos serviços compactos** | Ligado, Desligado | Desligado | esconde a thread e o contexto vazio e encurta os UUIDs do contexto; o botão da barra do log muda esta mesma opção |
| **Mostrar o consumo dos serviços** | Ligado, Desligado | Ligado | memória e CPU de cada serviço na janela Serviços e no mural ao vivo, pedidos ao daemon a cada 5 s enquanto estão abertos; desligado, o app nem pede |

### Navegador

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Navegador dentro da janela** | Ligado, Desligado | Ligado | no app desktop, o [Navegador](../guias/integracoes/navegador.md) abre as páginas na janela, e os agents usam as mesmas abas; desligado, um Chrome sem janela mostrado em imagens |
| **Abrir links no Navegador** | Todos, Só desta máquina, Nenhum | Todos | no app desktop, que links do app [abrem no Navegador](../guias/integracoes/navegador.md#abrir-os-links-do-app-aqui); os outros vão para o navegador do sistema, e **Ctrl** + clique inverte |
| **Abas do navegador** | Em cima, Na lateral, Na lateral, só ícones | Em cima | onde ficam as [abas do Navegador](../guias/integracoes/navegador.md#organizar-as-abas); na lateral, cada tarefa tem o seu grupo |
| **Acompanhar o agent no navegador** | Ligado, Desligado | Ligado | quando o agent da conversa aberta abre uma página, o painel do [Navegador](../guias/integracoes/navegador.md#acompanhar-o-agent) vai para a aba dele; desligado, a aba só aparece na lista |
| **Mostrar o agent trabalhando no navegador** | Ligado, Desligado | Ligado | um halo pulsa em volta da página enquanto um agent a usa, e a barra de endereço diz qual agent, com o botão **Parar** |
| **Buscador do navegador** | Google, DuckDuckGo, Bing, Brave Search | Google | onde a barra de endereço do Navegador busca o que não é um endereço |

## Aparência

### Tema e cor

Em **Tema e cor → Cor da área central → Personalizada**, escolha uma cor pelo mapa, pelo código HEX
ou pelos três canais RGB. As últimas oito cores ficam em `av.settings.colors` neste dispositivo.

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Modo** | Sistema, Claro, Escuro | Sistema | claro, escuro ou seguir o sistema |
| **Tema** | Grafite, Indigo, Vidro, Liquid Glass, Obsidian Glass, Aurora Glass, Ardósia, Areia, Papel, Névoa, Crepúsculo, Oliva, Orquídea, Argila, Anime, Pixel, Estúdio, Metrô, Gruvbox, Catppuccin, Nord, Rosé Pine, Everforest, Kanagawa, Tokyo Night, Alto contraste | Grafite | paleta do app; cada tema acompanha o **Modo** e tem uma miniatura na escolha |
| **Cor de destaque** | Do tema, Neutro, Indigo, Azul, Ciano, Verde, Âmbar, Rosa, Violeta | Do tema | cor dos botões principais e destaques |
| **Onde entra o destaque** | Cabeçalho e lateral, Seleção, Blocos (qualquer combinação) | nenhum | além dos botões principais e do foco, onde a cor de destaque aparece: no fundo do cabeçalho e da lateral de projetos, no que está selecionado (link da tela, linha, cartão, aba) e no fundo dos blocos (só os de fora: o cartão dentro de outro fica no tom normal, e as bordas não mudam). O tom é sempre leve, para o texto continuar legível |
| **Forma das peças** | Do tema, Plana, Relevo, Pixel | Do tema | como botões, campos e blocos são desenhados, em qualquer tema: sem sombra, em relevo como teclas, ou com o contorno em degrau do Pixel. Do tema usa a do Pixel no Pixel, o relevo no Estúdio, e a sombra leve nos outros |
| **Ícone do app** | agent-vision ou um ícone da [Loja](../guias/app/loja.md) | agent-vision | o ícone do cabeçalho, da aba do navegador, da janela e da [bandeja](../comecar/daemon-e-app.md#fechar-para-a-bandeja). O menu de aplicativos e o executável ficam sempre com o do agent-vision, e no Linux as barras que leem o ícone do menu também |

O tema pode ser um do app, um da [Loja](../guias/app/loja.md) ou um [feito por você](../guias/app/loja.md#fazer-um-tema-com-as-suas-cores). Quando ele sugere um estilo,
como cantos ou fontes, **Usar o estilo** aparece embaixo da lista, e **Desfazer** volta ao que estava enquanto a tela estiver aberta.

#### Código e terminal

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Cores do código** | Do tema, Padrão do app, Gruvbox, Catppuccin, Nord, Rosé Pine, Everforest, Kanagawa, Tokyo Night, ou um tema seu ou da loja que as traga | Do tema | as cores do código na conversa, no editor de arquivos e nos diffs |
| **Cores do terminal** | as mesmas | Do tema | as 16 cores que os programas usam; o fundo e o texto são sempre os do tema |

Com **Do tema**, os sete temas de editores usam as cores deles, e os outros temas do app, as do app. [Compare as cores do código](../imagens/loja/cores-do-codigo.png) em cinco casos.

#### Gráficos

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Cores dos gráficos** | Padrão do app, Do tema, Cor de destaque, Oceano, Pôr do sol, Pastel, Gruvbox, Catppuccin, Nord, Rosé Pine, Everforest, Kanagawa, Tokyo Night, ou um tema seu ou da loja que traga cores de terminal | Padrão do app | as cores das barras de contexto e de tokens da conversa, dos gráficos do [Uso](../guias/app/uso.md#cores) e dos gráficos nas respostas e nos plugins |

**Do tema** usa as cores do terminal do tema em uso; num tema que não as traz, ficam as do app. **Cor de destaque** pinta tudo em tons de uma cor só.
[Compare as paletas](../imagens/loja/cores-dos-graficos.png) com dados fictícios.
O aviso de contexto cheio continua âmbar a partir de 80% e vermelho a partir de 95%, e os limites do plano ficam na cor da marca.

O tema **Anime** combina rosa e índigo com retícula de mangá no cabeçalho e sombras marcadas nos
painéis.

O tema **Pixel** tem cara de videogame antigo: tons pastel no claro e de fliperama no escuro, contorno grosso,
botões em relevo e fonte pixelada em títulos e botões. O texto corrido, o código e o terminal mantêm as fontes do
app.

O tema **Estúdio** imita um rack de áudio: metal escovado, teclas em relevo, parafusos nos painéis, estados
acesos como LEDs, medidores dos limites em segmentos e números grandes num mostrador de 7 segmentos.

O tema **Metrô** segue a sinalização de transporte: letra de placa nos títulos, faixa com as cores das linhas
no cabeçalho, amarelo no que está escolhido e um selo redondo com a inicial de cada projeto. Quando uma
tarefa muda de estado, o nome do estado vira como a palheta de um painel de partidas (a preferência
**Reduzir animações** desliga).

#### Efeitos de vidro

Em **Aparência**, escolha **Vidro** para laterais foscas em tons de azul acinzentado e painéis contínuos.
Os outros três temas de vidro separam o cabeçalho, a área central e as laterais com pequenos espaços.

- **Liquid Glass** combina reflexos claros e tons de água. Substitui o antigo Vidro 3D nas preferências salvas.
- **Obsidian Glass** usa vidro fumê no escuro e cinza perolado no claro, com destaque neutro.
- **Aurora Glass** distribui luz violeta, rosa e verde nas laterais.

Os quatro temas compartilham as preferências de **Efeitos de vidro**.
Transparência, desfoque, reflexos e sombras têm quatro níveis cada, com **Do tema** como padrão.
Com **Cor da área central → Do tema**, todas as telas acompanham a transparência do vidro, assim como
os painéis de ferramentas. A área de leitura do chat tem menos transparência que as laterais.
Escolher outra cor para a área central mantém esse fundo nas telas sem alterar o vidro das laterais.

O fundo começa em **Gradiente**. Para uma cor uniforme, selecione **Sólido**. Para usar uma foto, clique em
**Escolher imagem** e selecione um PNG, JPEG ou WebP de até 12 MB. O app guarda uma cópia de até 2560 pixels
no lado maior no daemon, igual em todas as janelas, e uma cópia local no
IndexedDB para abrir mais rápido. Voltar ao gradiente ou restaurar os ajustes mantém a foto disponível.
**Excluir imagem** apaga a foto compartilhada e a cópia local e preserva o arquivo original; a cópia antiga da
chave `glass`, de antes da migração, continua guardada sem ser exibida.

### Tipografia

Em **Tipografia**, abra a lista de cada uso para ver as amostras e pesquisar pelo nome. O tamanho
do código e a largura do painel de detalhes aceitam tanto o controle deslizante quanto o valor digitado. Todos oferecem o mesmo catálogo
de famílias, a opção **Do sistema** e **Instalada** para digitar o nome de uma fonte local.
O catálogo inclui Geist, Inter, Roboto, IBM Plex Sans, Atkinson Hyperlegible, Barlow Semi Condensed,
Overpass, Jersey 10, Source Serif 4, Newsreader, Literata, Geist Mono, JetBrains Mono, IBM Plex Mono
e 7 segmentos. Esta última desenha algarismos e pontuação, com outra fonte para as letras.
Para manter colunas alinhadas no terminal, prefira uma das fontes Mono.

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Fonte dos títulos** | Catálogo comum, Do tema | Do tema | fonte dos títulos e botões, em qualquer tema; cada opção aparece escrita nela. Do tema é a Geist, menos no Pixel (Jersey 10), no Estúdio (Barlow) e no Metrô (Overpass) |
| **Fonte dos números** | Catálogo comum, Do tema | Do tema | fonte dos números grandes do Início, do Uso e da página do projeto. Do tema é a Geist, menos no Estúdio (7 segmentos) e no Metrô (Overpass) |
| **Fonte da interface** | Catálogo comum | Geist | menus, rótulos, listas, lateral e quadro. **Instalada** pede o nome de uma fonte instalada no computador (só letras, números, espaço, ponto, hífen e sublinhado); sem ela, vale a Geist |
| **Fonte do texto** | Catálogo comum, Igual à interface | Igual à interface | texto de leitura: respostas do agent, Markdown, notas e descrição dos work items. O código dentro do texto continua na fonte do código |
| **Fonte do código** | Catálogo comum | Geist Mono | blocos de código, diffs, editor e terminal |
| **Tamanho da fonte** | Pequeno, Médio, Grande | Médio | |
| **Tamanho da letra no código e no terminal** | 11 a 16 (px) | 13 | código, editor e [terminais](../guias/app/terminais.md) |

### Layout e movimento

**Espaçamento**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Densidade** | Confortável, Compacta | Confortável | espaçamento da interface |
| **Janelas** | Do tema, Separadas, Coladas | Do tema | separadas: a lateral, a tela e as janelas da direita e de baixo têm moldura própria, com espaço entre elas, como no VS Code; coladas: encostam uma na outra, divididas por um traço; do tema: separadas nos temas de vidro e coladas nos outros |
| **Espaço entre as janelas** | Do tema, 2, 4, 6, 8, 12, 16 px | Do tema | com as janelas separadas; do tema é 6 px, ou o espaço próprio dos temas de vidro com profundidade |
| **Arredondamento** | Nenhum, Pequeno, Médio | Nenhum | cantos dos componentes |

**Abas e faixas**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Barras das janelas de ferramentas** | Ligado, Desligado | Ligado | faixas com os botões das [janelas de ferramentas](../guias/app/README.md#janelas-de-ferramentas) nas bordas, mais a documentação; desligadas, **Atividade**, **Chats e terminais** e a documentação vão para o cabeçalho |
| **Estilo dos grupos de abas** | Preenchido, Linha | Preenchido | como a barra de abas mostra um [grupo](../guias/app/chat.md): um fundo da cor dele, ou o nome numa caixa e uma linha da cor dele nas abas |
| **Posição da linha do grupo** | Em cima, Embaixo | Em cima | no estilo Linha; embaixo, a linha da aba ativa fica mais grossa, para se destacar da do grupo |
| **Cor da aba ativa no grupo** | Do tema, Do grupo | Do tema | a cor de destaque, como fora dos grupos, ou a do grupo em que a aba está |

**Animações**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Reduzir animações** | Seguir sistema, Sempre, Nunca | Seguir sistema | vale para a abertura e o fechamento de diálogos, a entrada do texto e o cursor |
| **Entrada do texto** | Suave, Desfoque, Subindo, Desligada | Suave | como o texto novo entra na conversa ao vivo e no mural ([conversa](../guias/app/tarefa.md#conversa-linha-do-tempo-e-comunicação)) |
| **Cursor ao escrever** | Ligado, Desligado | Ligado | cursor no fim da resposta enquanto o agent escreve |

**Rostos dos agents**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Mostrar os rostos dos agents** | Ligado, Desligado | Ligado | o rosto de quem trabalha na tarefa ao lado do nome: o do bot que a abriu, senão o do preset, senão o da CLI. Aparece no cabeçalho da tarefa e do chat, acima de cada resposta da conversa, na linha de entrega (quem entregou), na árvore de delegação, na aba Comunicação (as tarefas que falam; as sessões continuam com as iniciais), no mural ao vivo (também nos ajudantes), na lateral, na tabela de tarefas, no quadro, na janela Atividade, na paleta de comandos e no Início e no Uso. O rosto da CLI aparece também na linha do campo da conversa, no seletor de agent do chat novo e do **Delegar tarefa** e no assistente de configuração. Desligado, fica o selo do bot e a bolinha da marca como antes |
| **Identificação da CLI** | Ao lado do nome, Sobreposto ao avatar, Oculto | Ao lado do nome | para bots e presets, mostra a CLI depois do nome no chat, na segunda linha da lateral, nos metadados do quadro e em um selo no mural. A sobreposição usa o ícone oficial no canto inferior direito. Ocultar mantém o avatar principal. |
| **Estado no rosto** | Ligado, Desligado | Desligado | anel na cor do estado em volta do rosto no cabeçalho, no chat e no mural, que pulsa enquanto a tarefa roda (para com **Reduzir animações**). Só com os rostos ligados |

### Lateral

**Aparência da lista**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Densidade da lateral** | Compacta, Confortável | Compacta | ajusta o espaço entre linhas. No modo compacto, quando há espaço, a data do chat fica ao lado do título |
| **Linhas do título** | Uma linha, Duas linhas | Duas linhas | limita a altura dos títulos das conversas, tarefas e sessões |
| **Datas na lateral** | Relativas, Completas, Ocultas | Relativas | mostra o tempo decorrido ou a data local. A duração das tarefas em andamento continua visível |
| **Atividade ao lado dos projetos** | Número com cor, Apenas indicador | Número com cor | como a lateral mostra as tarefas ativas (na fila ou rodando) de cada projeto |

**O que aparece**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Agrupar projetos por pasta** | Ligado, Desligado | Ligado | mostra os projetos dentro das pastas em que estão no disco; desligado, uma lista só |
| **Mostrar informações Git nos projetos** | Ligado, Desligado | Ligado | mostra a branch e as alterações abaixo do nome do projeto |
| **Sempre mostrar filtros adicionais** | Ligado, Desligado | Desligado | deixa os filtros de fixadas e etiquetas visíveis abaixo dos estados |
| **Backlog na barra lateral** | Ligado, Desligado | Ligado | a seção **Backlog** de cada projeto com planejamento ([Planejamento](../guias/app/planejamento.md)) |
| **Manter itens aceitos na barra lateral** | Ligado, Desligado | Desligado | desligado, itens aceitos saem da seção, a não ser que tenham filhos em aberto |

**Sessões**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Sessões locais na lateral** | Todas, 7, 30 ou 90 dias | Todas | esconde as sessões sem uso há mais tempo; a aberta continua e a busca ainda as encontra |
| **Detalhes nas sessões** | Tudo, Só o estado, Compacto | Tudo | o que cada cartão de sessão mostra. **Tudo**: estado do [hook](../guias/app/ao-vivo.md#estado-das-sessões-do-terminal) (rodando ou aguardando você), modelo, mensagens, última ação e subagents aninhados, com erros, tokens e duração na dica. **Só o estado**: rodando ou aguardando você. **Compacto**: só título, agent, custo e horário. Nos dois primeiros, rodando e aguardando vêm antes das demais e não somem por idade |
| **Sessões das tarefas do av** | Ligado, Desligado | Desligado | lista também as sessões das CLIs que pertencem a uma tarefa do av, com o selo **Tarefa** |
| **Sessões ativas** | Terminal aberto ou uso recente, Só terminal aberto | Terminal aberto ou uso recente | uso recente conta também as sessões com histórico alterado nos últimos 5 minutos |

Ver [Sessões locais](../guias/app/sessoes.md#na-lateral).

## App

### Geral

**Idioma**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Idioma** | Inglês, Português (Brasil), Sistema | Sistema | idioma da interface; **Sistema** segue o idioma do navegador ou do sistema (português se for `pt*`, senão inglês), também quando ele muda com o app aberto |

**Janela e segundo plano**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Ao fechar o app** | Perguntar, Deixar rodando, Parar tudo | Perguntar | o que acontece com [o daemon que o app abriu](../comecar/daemon-e-app.md#ao-fechar-a-janela). **Perguntar** só aparece com algo rodando ou programado; sem nada, ele encerra junto |
| **Fechar para a bandeja** | Ligado, Desligado | Desligado | só no app desktop: fechar a janela só a esconde, com o ícone na bandeja do sistema, para reabrir na hora. **Ao fechar o app** passa a valer no **Sair** do ícone ([Fechar para a bandeja](../comecar/daemon-e-app.md#fechar-para-a-bandeja)) |

**Cabeçalho**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Gasto de hoje na Atividade** | Ligado, Desligado | Ligado | soma o que as tarefas e as sessões locais das CLIs consumiram hoje (fuso local), como a tela Uso |
| **Janela do assistente** | Ligado, Desligado | Ligado | a janela **Assistente**, ao lado de qualquer tela (`Alt+3`) |

**Contagens**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Contagem no título da janela** | Ligado, Desligado | Ligado | tarefas em execução (inclusive aguardando subtarefas ou com entrega retida) e falhas não vistas no título, como `(2 ▶ · 1 ✕) agent-vision`, mais um `✦` com algo [não visto do Assistente](../guias/app/assistente.md#o-que-você-ainda-não-viu) |
| **Contar subtarefas** | Ligado, Desligado | Desligado | as contagens do topo, da lateral e do título somam as subtarefas delegadas pelos agents |
| **Chats no quadro e nas contagens** | Ligado, Desligado | Ligado | os seus chats e o que eles delegam entram no quadro, nas contagens, na página do projeto, na tabela, no CSV e no resumo do dia ([Quadro](../guias/app/quadro.md#chats)) |
| **Falhas na Revisão** | Nenhuma, As de hoje, Últimos 7 dias | As de hoje | quais tarefas que falharam a janela [Revisão](../guias/app/revisao.md) lista |

**Computador**

**Renderização gráfica (Linux)** aparece apenas no app desktop Linux (salvo em `<dados>/cef-renderer`; vale ao reabrir o app e pode ser sobrescrito por [`AV_CEF_RENDERER`](ambiente.md#outras-variáveis)): **Automático** (padrão; sem VSync da GPU no Wayland/XWayland, com Vulkan ou, no driver da NVIDIA, OpenGL, e o padrão do CEF no X11 puro), **Vulkan** (na NVIDIA pode derrubar a renderização e deixar a janela cinza), **Máximo** (escolhe entre Vulkan e OpenGL do mesmo jeito e, no XWayland, desenha na taxa do monitor mais rápido: se não houver um monitor principal definido no XWayland, o app define esse enquanto está aberto; se houver, vale a taxa dele) ou **Padrão do CEF**.

**Assistente de configuração** reabre o assistente da primeira abertura (idioma, tema e avisos, agents,
projeto, padrões de delegação, ligações e primeira tarefa; ver [App desktop](../guias/app/README.md#primeiros-passos)).

#### Sono do computador

**Sono do computador** (guardado pelo daemon, vale na hora) impede que o computador durma por inatividade no meio de um turno e
mostra se ele está segurando agora.

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Não deixar o computador dormir com agent trabalhando** | Ligado, Desligado | Ligado | segura enquanto houver uma tarefa trabalhando, também com comandos em segundo plano, e solta alguns segundos depois da última |
| **Também na bateria** | Ligado, Desligado | Desligado | desligado, o computador pode dormir enquanto a bateria descarrega; ao ligar na tomada, volta a segurar em até 30 segundos |

- **O que não conta:** tarefa parada, na fila (horário, limite, vaga), esperando a sua resposta ou esperando uma subtarefa, que conta por si. A tarefa
  [aberta no terminal](../guias/app/terminais.md) conta até 15 minutos depois da última coisa que a CLI escreveu na conversa.
- **O que ainda faz dormir:** fechar a tampa ou suspender à mão pode suspender mesmo assim. Em alguns sistemas Linux acontece o
  contrário, e o pedido de suspender é recusado enquanto o agent trabalha.
- **A tela** apaga e bloqueia como sempre. A exceção é o Linux que recusa segurar o sono (uma sessão remota, por exemplo): ali o agent-vision
  segura só a inatividade, e alguns ambientes usam esse sinal para apagar ou bloquear a tela.
- **Requisitos:** no Linux, o `systemd-inhibit` (do systemd); no Windows, nada. Sem ele, ou se o sistema recusar, o bloco mostra
  **Não disponível neste sistema** com o motivo, e o daemon só tenta de novo ao reiniciar ou quando você muda a opção. Se o
  sistema só demorou a responder, ele tenta outra vez a cada 30 segundos enquanto houver trabalho.

Para conferir por fora: `systemd-inhibit --list` no Linux, `powercfg /requests` (como administrador) no Windows.

### Notificações

**Quando avisar**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Avisar quando uma tarefa termina** | Ligado, Desligado | Ligado | liga ou desliga todos os avisos de tarefa |
| **Avisar quando uma tarefa**: **Termina** | marcado ou não | marcado | |
| **Falha** | marcado ou não | marcado | |
| **É cancelada** | marcado ou não | desmarcado | |
| **Fica pronta para revisar** | marcado ou não | marcado | worktree aguardando merge |
| **Espera a sua resposta** | marcado ou não | marcado | o agent parou para [perguntar](../guias/app/tarefa.md#perguntas-do-agent), ou o Assistente ou um bot [pediu uma aprovação](../guias/app/notificacoes.md#quando-o-app-avisa) |
| **Avisar também de subtarefas delegadas por outros agents** | marcado ou não | desmarcado | |
| **Avisar quando um work item mudar** | Ligado, Desligado | Ligado | o que a [vigia do board](../guias/integracoes/azure-devops.md#vigia-do-board) viu: comentário, estado, coluna, responsável, prazo, bloqueio, item que entrou ou saiu e menções |
| **Avisar quando uma tarefa passar de (US$)** | valor | vazio (desligado) | um aviso, uma vez, enquanto a tarefa roda |

**Como avisar**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Onde avisar** | Sistema + app, Só no app, Só do sistema | Sistema + app | sistema + app usa a notificação do sistema com a janela fora de foco e um aviso no app em outra tela |
| **Tocar um som curto** | marcado ou não | desmarcado | |
| **Permissão do sistema** | Concedida, Negada, Ainda não pedida, Não suportada aqui | (do sistema) | não é preferência: mostra a permissão de notificação e, enquanto ninguém respondeu, **Pedir permissão** |

**Testar notificação** mostra um aviso de exemplo com as escolhas atuais. Ver
[Notificações](../guias/app/notificacoes.md).

**Resumo do dia**

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Resumo do dia como notificação** | Desligado, 09:00, 12:00, 17:00, 18:00, 20:00 | Desligado | uma notificação por dia com as tarefas de hoje (com o app aberto) |

### Atalhos

| Opção | Padrão | O que faz |
| --- | --- | --- |
| **Atalhos de teclado** | Ligado | liga ou desliga todos os atalhos; o `Ctrl+K` sempre abre a paleta |
| lista de ações (**Mudar**, **Tirar**, **Padrão**) | teclas padrão | muda a tecla de cada ação; guardado em `keymap` |

Ver [Atalhos e paleta](../guias/app/atalhos-e-paleta.md) e a lista em [Atalhos](atalhos.md).

## Extensões

### Plugins

Sem preferências do app: o estado do sandbox dos plugins, a lista dos plugins da pasta do daemon, com o
estado de cada um, o de execução (rodando, bloqueado ou caiu, com o motivo) e o
[resumo das últimas 24 horas](../guias/plugins.md#saber-se-o-plugin-está-funcionando), por quantos dias guardar esse uso
(**Desligado**, 7, **30** ou 90; opção do daemon), a aprovação das permissões ao
ligar, o formulário de configurações de cada plugin e os logs (relidos enquanto abertos). Ver
[Plugins](../guias/plugins.md).

### Provedores

A página **Provedores** agrupa as preferências de repositórios e work items, e o [Webhook](../guias/integracoes/webhook.md).
**Benchmarks** e **Plugins** têm entradas próprias na lateral. A configuração de cada plugin fica no cartão dele.

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Mostrar só repositórios que precisam de atenção** | Ligado, Desligado | Ligado | filtra o bloco **Repositórios** da visão geral; erros continuam visíveis |
| **Intervalo de atualização dos repositórios** | 1, 5, 10, 15, 30 min | 5 min | frequência de atualização na visão geral e na tela do projeto |
| **Encurtar os títulos dos work items** | Ligado, Desligado | Ligado | ver [Janela Work items](../guias/integracoes/github.md#janela-work-items) |
| **Tags que indicam bloqueio** | texto, separado por vírgula | `blocked, bloqueado, bloqueada, impedido, impedida` | destaca o item na janela Work items; vale também a tag que começa com uma delas (`bloqueado-externo`) |
| Provedores **(daemon)** | | | ver [GitHub](../guias/integracoes/github.md) e [Azure DevOps](../guias/integracoes/azure-devops.md) |

### Loja

Em **Extensões → Loja**. Ver [Loja](../guias/app/loja.md).

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Procurar versões novas** | ligado, desligado | ligado | pergunta à loja se o que você instalou tem versão nova, ao abrir e a cada 6 horas, e marca o botão da Loja no cabeçalho. Sem nada instalado, não pergunta |
| **Atualizar sozinho** | ligado, desligado | desligado | instala sem perguntar as versões novas de temas, visuais do Mundo, mascotes e ícones. Plugin sempre espera o clique |

## Segurança

### Cofre

Cadastre ou troque segredos e consulte os usos e o histórico em [Cofre](../guias/conexoes.md#cofre).
A chave da fonte de benchmarks é só dela e se cadastra em **Benchmarks**.

### Tokens da API

Sem preferências do app: os tokens com escopo **(daemon)** para sistemas externos, com nome, permissões
(escopos), data de criação e último uso ("nunca usado" se ainda não foi usado). **Novo token** pede o nome
(até 64 caracteres) e ao menos um escopo, cada um com a descrição; `tasks:write` avisa que executa agents.
Ao criar, o valor (`avt_...`) aparece uma única vez, com **Copiar**: fechar o diálogo o descarta, e o daemon
guarda só o hash. **Revogar** pede confirmação, e o token para de valer no pedido seguinte. O daemon recusa
o 51º token, e a mensagem dele aparece no diálogo. O token mestre (arquivo `token` ao lado do banco), usado
pelo app e pela CLI, alcança tudo e não aparece aqui. Ver [Automação pela API](../guias/automacao.md) e a
[tabela de escopos](api-rest.md#escopos-dos-tokens).

## Sistema

### Estado e diagnóstico

Esta página é só leitura: como está rodando o daemon. A maior parte dos valores vem do ambiente em que ele subiu (as
variáveis `AV_*`, ver [Ambiente](ambiente.md)); os benchmarks também usam o que foi salvo no app, e a linha
deles leva a **Configurar**.

- **Topo**: o estado da conexão, com o motivo e a hora da última leitura boa: *conectado*, *conectado, com
  problemas* (o `GET /api/health` responde, mas o `GET /api/system` falha, a versão mudou ou a saúde veio
  sem as tarefas), *acesso negado* (o daemon recusou o token), *daemon indisponível* (nem o `/api/health`
  responde) e, quando a última leitura falhou, o aviso de que a tela mostra a anterior. Ao lado, um resumo
  (versão, tempo no ar, tarefas rodando e na fila, processos de CLI, memória e CPU), **Verificar novamente**
  (relê tudo e pergunta de novo a versão e o login às CLIs) e **Copiar diagnóstico**.
- **Atenção**: cada problema encontrado, os erros primeiro, com **Ver**, que abre o grupo, ou a página da CLI, e destaca a linha.
  Entram: CLI com `AV_*_BIN` apontando para um caminho que não existe (a CLI que só falta no PATH não é
  problema, a não ser que falte todas), CLI que não responde a `--version` ou está sem login na conta principal, `gh`/`az` sem login ou com
  caminho errado, editor não encontrado, sandbox dos plugins
  indisponível (menos no sistema sem sandbox), plugins com falha ou bloqueados, atualizações perdidas,
  linhas de log desconhecidas e benchmarks desatualizados. O login que falta vem com o comando para copiar. Quem monta a lista é o
  daemon (`GET /api/problems`): o painel do [assistente](../guias/app/assistente.md#ao-lado-de-qualquer-tela) e o `av doctor` mostram a mesma.
- **Grupos**, que abrem e fecham (pelo teclado também: o título é um botão). Um grupo com problema abre
  sozinho uma vez. Cada linha mostra o valor em uso, a variável `AV_*` que o define (com copiar), se o valor
  é o padrão, foi salvo no app (nos limites de subtarefas) ou foi definido no ambiente (`env_set` de `GET /api/system`; o app não presume padrão quando
  não sabe) e um link de ajuda para a página do assunto. Caminhos e endereços têm botão de copiar.
  - **Ferramentas externas**: as CLIs dos plugins oficiais (`gh`, `az` e, opcionais, `ai-memory` e `code-index`) e o
    editor pelo `GET /api/system/tools`, com origem, caminhos, versão e login. As CLIs dos agents ficam em
    [CLIs](#página-da-cli).
  - **Daemon e armazenamento**: endereço, processo, ciclo de vida (no app desktop), início, banco (com a cópia ao trocar de versão) e
    tamanho, worktrees, skills, clientes conectados e atualizações perdidas.
  - **Orquestração e fila**: servidor MCP, níveis, subtarefas simultâneas, a supervisão do plano
    (repetições e correções por item, prazo da tarefa planejada e preset alternativo), subtarefas por árvore
    e a janela em que elas contam (`AV_TREE_TASKS_WINDOW_HOURS`), tarefas ao mesmo tempo por projeto, espera
    antes de uma tentativa automática, limpeza, retomar interrompidas, execuções de bot e mudanças do
    assistente por hora.
  - **Sessões e permissões**: sessões vivas das CLIs (com elas desligada, os prazos dela somem), prazo
    da permissão, saída das ferramentas, indexação e atualização das sessões e pasta dos limites.
  - **Conexões e MCP**: validade da credencial vinda de comando ou do cofre (`0` é *Consultar a cada uso*) e o fim
    do processo stdio ocioso.
  - **Plugins e sandbox**: o bubblewrap (ferramenta, versão e o pedido em `AV_BWRAP_BIN`) ou por que está
    indisponível, separando o sistema sem sandbox do bubblewrap que falta ou não funciona; a pasta e a
    contagem de plugins ativos, bloqueados e com falha, com **Abrir Plugins**. O daemon confere o sandbox
    uma vez, ao subir: depois de corrigir, reinicie o daemon.
  - **Serviços e ambiente**: shell e a sintaxe dele, serviços de pé, terminais abertos, parada e saúde dos
    serviços, serviços de tarefas e pastas de JDKs.
  - **Automações e agendamentos**: relógio dos agendamentos, as vigias (work items, PRs dos bots, PRs das tarefas)
    e o cache do estado dos repositórios.
  - **Benchmarks**: modelos em cache, plano, validade, de onde vem a chave (nunca o valor) e quando foram
    buscados.
  - **Logs**: os últimos registros do app e do daemon juntos, do mais novo para o mais antigo, com filtro por arquivo, por nível e
    busca, **Copiar** e, no app desktop, **Abrir pasta dos logs**. Embaixo, a pasta, o que é registrado (`AV_LOG`) e o tamanho máximo
    (`AV_LOG_MB`). O que vai para cada arquivo está em [Logs](../comecar/daemon-e-app.md#logs).
  - **Compatibilidade dos logs**: por agent, as linhas JSON que o daemon leu desde que subiu, na saída das
    tarefas e nos logs das sessões locais, e quantas nenhum parser reconheceu, com os tipos mais frequentes.
    Os tipos que não trazem uso ficam numa lista de ignorados com o motivo de cada um (`session_stats.rs` e
    `adapters/`). Um tipo novo aqui costuma ser mudança de formato da CLI, e o uso dela pode estar
    subcontado.

Os prazos saem como duração ("5 min"), os intervalos como frequência ("a cada 5 s"), e o zero diz o que
faz ("desligada", "Consultar a cada uso").

**Diagnóstico** abre um relatório em texto para colar numa issue e mostra tudo o que vai sair antes de você escolher **Copiar
diagnóstico** ou **Salvar em arquivo**. Ele tem só uma lista fechada de campos (`diagnosticReport` em
`app/src/lib/system-diagnostics.ts`): nunca token, credencial, conta logada ou valor de variável de ambiente (das variáveis,
só os nomes das definidas). Com **Esconder caminhos pessoais** (ligado ao abrir), a pasta do usuário vira `~`. O uso de plugins
e ferramentas vai com apelidos no lugar do que você nomeou: `conexão 1`, `ferramenta 1`, `plugin 1` e `domínio 1`. Só os plugins
que vêm com o app e os domínios públicos deles saem pelo nome. No fim vão os últimos erros e avisos
dos [logs](../comecar/daemon-e-app.md#logs) do app e do daemon. Eles saem como foram registrados, só com os segredos de formato conhecido
mascarados: leia antes de mandar. No terminal, `av diagnostics export` mostra essa parte do uso em
JSON, e `--output` a grava num arquivo.

A busca da central de Configurações também acha as linhas do Sistema, pelo rótulo, pelo nome da variável
(`AV_MAX_RUNNING`, `AV_JDK_DIRS`, também por pedaço, como `max_running`) ou por palavras como `bubblewrap`;
**Abrir Sistema** abre o grupo e destaca a linha. As de um agent só abrem na página dele.

O que quase não muda (`GET /api/system`) é lido quando a aba abre, quando o WebSocket reconecta e no
**Verificar novamente**; a saúde e o gasto das últimas 24 h (`GET /api/health`) e a memória e a CPU
(`GET /api/usage`, ver [Consumo de memória e CPU](consumo-de-recursos.md)) são relidos enquanto a aba está
aberta. Com o daemon separado do app, o card se chama **Memória e CPU do daemon**, porque
a medida não inclui o app. No app desktop, o botão **Detalhes do app** nesse card abre o detalhamento por papel
de processo (processo principal, interface/renderer, GPU e auxiliares do CEF), somando o PSS real no Linux
(sem contar bibliotecas compartilhadas como `libcef.so` várias vezes). "Atualizações perdidas" são as que clientes lentos perderam (ver [`resync`](websocket.md#resync)).

### Atualizações

Ver [Atualizar](../guias/app/atualizar.md).

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Procurar versão nova** | ligado, desligado | ligado | pergunta ao GitHub qual é a última versão, ao abrir e a cada 6 horas, e avisa no cabeçalho |
| **Canal de atualização** | Estável, Beta | Estável | se as [versões em teste](../guias/app/atualizar.md#canal-de-atualização) também são oferecidas. Guardado pelo daemon: vale para o app, o daemon e a `av` |
| **Mostrar o que mudou depois de atualizar** | ligado, desligado | ligado | na primeira abertura em uma versão nova, um aviso leva às notas dela |
| **Versão do agent-vision** | **Procurar agora** | | mostra a versão do app, a do daemon e a última publicada; consulta na hora, também com a procura automática desligada |

### Limites

**Limite de CPU e memória** (daemon), desligado por padrão e só no Linux com systemd: um teto para a soma de tarefas,
serviços e terminais, para um build pesado não travar o app e o resto do computador
([decisão](../contribuir/decisoes/0048-limite-de-cpu-e-memoria.md)).

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **CPU** | 25% a 100% | 70% | parte de todos os núcleos; com a CPU disputada, os outros programas passam na frente, mesmo em 100% |
| **Memória** | 25% a 90% | 60% | no teto, o sistema encerra um dos processos, e a tarefa ou o serviço dele pode falhar |

Vale para o que abrir depois de ligar; reinicie o que já estava rodando. O uso de disco não é limitado.

#### Limites de subtarefas

Em **Orquestração e fila** (daemon), cinco campos mudam quanto uma tarefa pode delegar, esperar e ser acordada. O valor é salvo no banco ao
apertar Enter ou sair do campo e vale na hora, em todas as janelas.

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Níveis de subtarefas** | 0 a 10 | 2 | quantos níveis de subtarefas uma tarefa pode abrir; com 0, nenhuma tarefa delega |
| **Subtarefas simultâneas** | 1 a 100 | 10 | quantas rodam ao mesmo tempo por árvore; as outras esperam na fila |
| **Subtarefas por árvore** | 0 a 1000 | 50 | quantas podem ser criadas dentro da janela de `AV_TREE_TASKS_WINDOW_HOURS`; com 0, nenhuma tarefa delega |
| **Esperas por conversa** | 0 a 50 | 5 | quantas tarefas que não delegou uma conversa pode [esperar](../guias/orquestracao.md#esperar-algo-que-não-foi-delegado) ao mesmo tempo; com 0, os agents não recebem as ferramentas |
| **Turnos abertos por achados** | 0 a 20 | 3 | quantos turnos os [achados graves](../guias/orquestracao.md#avisos-e-achados-no-meio-do-trabalho) de uma subtarefa abrem na conversa parada que a delegou; com 0, o achado espera o próximo turno |

Um campo alterado ganha o botão de restaurar o padrão. Se a variável do limite estiver definida com um valor válido, ela
vale mais, e o campo aparece travado com o nome dela
([qual valor vale](ambiente.md#limites-de-subtarefas)). O efeito sobre o que já está rodando está em
[Orquestração](../guias/orquestracao.md#limites-por-árvore).

### Custo e manutenção

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Custo mostrado** | Gasto + equivalente em API, Só o gasto real | Gasto + equivalente em API | o que entra em todo custo do app; com o equivalente em API, as assinaturas contam e o valor leva `~` ([Custos e limites](../conceitos/custos-e-limites.md#custo-mostrado-no-app)) |

Estas ficam guardadas no daemon:

| Opção | Valores | Padrão | O que faz |
| --- | --- | --- | --- |
| **Encerrar a tarefa quando o PR for mesclado** | Ligado, Desligado | Ligado | apaga a worktree e a branch [um dia depois de todo o trabalho estar num PR mesclado](../guias/app/manutencao.md#encerrar-quando-o-pr-é-mesclado) |
| **Limpar sozinho**, em Build das worktrees paradas | Desligado, ou depois de 1, 3, 7 ou 30 dias | Depois de 7 dias | apaga o [`target` do Cargo e o do Maven](../guias/app/manutencao.md#limpar-o-build-das-worktrees-paradas) nas worktrees das tarefas paradas |
| **Encurtar sozinho** | Desligado, ou depois de 30, 90 ou 180 dias | Desligado | [encurta o detalhe das ferramentas](../guias/app/manutencao.md#encurtar-o-detalhe-das-tarefas-antigas) nas tarefas antigas |

O resto são ações sobre o banco e o disco (apagar tarefas antigas, exportar e importar presets, bots e configurações, worktrees abertas). Ver [Manutenção](../guias/app/manutencao.md).

## Outras preferências guardadas no navegador

Fora da janela Configurações, o app lembra escolhas de tela em chaves `av.*` do `localStorage`:
`av.layout.*` (tamanhos e janelas), `av.zoom` (o tamanho de cada tela e janela), `av.board`, `av.boardView`, `av.boardPlan`, `av.boardWork`, `av.sidebar`, `av.taskView`, `av.taskTable`, `av.usage`, `av.commsLayout`,
`av.live.*`, `av.services.list`, `av.services.suggestions`, `av.workItems`, `av.dnd`, `av.workspace`, `av.drafts`, `av.setup` (o
assistente de configuração e o guia Primeiros passos) e
`av.delegateDraft`. Cada uma está descrita no guia da tela correspondente. Ver
[Armazenamento](../conceitos/armazenamento.md).
