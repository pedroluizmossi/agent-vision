# App desktop

Guias de cada tela e janela do app (Tauri + React) e os conceitos comuns da interface: projetos,
lateral, cabeçalho e janelas de ferramentas. Para subir o app, o daemon embutido e a UI no navegador,
veja [Daemon e app](../../comecar/daemon-e-app.md).

Como compilar e abrir o app está em [Instalação](../../comecar/instalacao.md#app-desktop). O app usa um
daemon que já esteja rodando ou sobe um embutido, que termina quando o app fecha; para que os agents
sobrevivam ao app, rode `av daemon` separadamente.

## Telas e janelas

| Página | O que cobre |
| --- | --- |
| [Visão geral](visao-geral.md) | a tela inicial (`#/`): blocos, Novo chat, Delegar rápido, limites do plano, Resumo, Personalizar |
| [Chat](chat.md) | `#/chat`: conversar com um agent numa pasta, as listas de conversas, comandos de barra, modo e diffs |
| [Delegar tarefa](delegar.md) | o diálogo de envio: modelo, esforço, agenda, encadeamento, tentativas, comparação |
| [Quadro](quadro.md) | colunas por estado, seleção em massa, filtros, faixas, board de work items, teclado |
| [Backlog do projeto](backlog.md) | épicos, features e tarefas; delegar uma tarefa, executar uma feature com um coordenador, revisão e aceite |
| [Planejamento no app](planejamento.md) | onde épicos, features e tarefas aparecem fora do backlog: lateral, execução, quadro, paleta, visão geral e uso |
| [Tela da tarefa](tarefa.md) | conversa, linha do tempo, detalhes, revisão do diff, mesclar, falhas, exportar |
| [Comunicação entre agents](comunicacao.md) | a aba **Comunicação** e as mensagens entre agents na conversa |
| [Todas as tarefas, Busca e Comparar](tarefas.md) | `#/tasks`, `#/search` e `#/compare` |
| [Mural ao vivo](ao-vivo.md) | `#/live`: tarefas, sessões, ajudantes e serviços rodando |
| [Diário](diario.md) | falas gravadas, resumo de tarefa e sessão, panorama do projeto, modelo de resumo |
| [Bots](bots.md) | `#/bots`: criar um bot (modelo, identidade, missão, vínculos, gatilhos), pedir ao bot, execuções, vínculos |
| [Agendamentos](agendamentos.md) | `#/schedules`: rodar um bot ou uma tarefa numa hora marcada, de uma vez ou sempre |
| [Bot de documentação](bot-de-documentacao.md) | a ação **Revisão de documentação**: parecer de um PR sobre a documentação, pendências, preparar e publicar |
| [Visão do projeto](projeto.md) | `#/projects/<id>`: saúde, commits, padrões, instruções, teto, pausa |
| [Sessões locais](sessoes.md) | as conversas das CLIs fora do app: ler, buscar, continuar, exportar |
| [Uso](uso.md) | `#/usage`: custo, tokens, gráficos, CSV e a regra de custo |
| [Terminais](terminais.md) | a TUI do agent e o shell num PTY do daemon, efeitos do terminal |
| [Painel inferior](painel-inferior.md) | a janela **Chats e terminais** |
| [Contas do Claude Code](contas.md) | várias pastas de configuração do Claude Code e os limites de cada uma |
| [Atividade](atividade.md) | a janela **Atividade**: jobs em segundo plano, tarefas, serviços e terminais rodando |
| [Revisão](revisao.md) | a janela **Revisão**: o que espera por você, conflitos antes do merge e arquivos em disputa |
| [Notificações](notificacoes.md) | avisos de fim de tarefa, alerta de custo, resumo do dia, **Não perturbe** |
| [Manutenção](manutencao.md) | apagar tarefas antigas, exportar/importar configuração, worktrees abertas |
| [Atalhos e paleta de comandos](atalhos-e-paleta.md) | a paleta, os atalhos de uma tecla e como mudá-los |

Janelas e assuntos com página própria fora desta pasta:

- **Serviços**: [Serviços](../servicos.md).
- **Work items** e o board do Azure DevOps ou do GitHub: [Azure DevOps](../integracoes/azure-devops.md) e
  [GitHub](../integracoes/github.md).
- **Ajuda** (o assistente do code-index): [code-index](../integracoes/code-index.md).
- Statusline do Claude Code: [Statusline](../statusline.md).
- Presets e modelos de tarefa: [Presets e modelos](../presets-e-modelos.md).
- Webhook de fim de tarefa: [Webhook](../integracoes/webhook.md).
- Todas as preferências da janela **Configurações**, aba por aba:
  [Configurações do app](../../referencia/configuracoes-do-app.md).

## Projetos

O app trabalha por **projetos**: adicione as pastas em **Adicionar**, na lateral (no desktop há um
seletor de pasta nativo).

- Só os projetos cadastrados têm as sessões locais do Claude Code, do Codex e do Oh My Pi lidas. Quem lê
  é o daemon, então elas aparecem no desktop e no navegador.
- Delegar uma tarefa exige escolher um projeto.
- Tarefas criadas pela CLI em outros diretórios aparecem à parte, com um botão para adicionar o diretório
  como projeto.
- Remover um projeto só para a leitura das sessões; tarefas e arquivos continuam onde estão.

## Lateral

A lateral de projetos é a janela de ferramentas **Projetos**. Ela também abre e fecha pelo botão no
canto do cabeçalho.

- Cada projeto lista as tarefas dele. A lista carrega 50 tarefas por vez (**Carregar tarefas mais
  antigas**).
- O alfinete ao lado do estado **fixa** a tarefa no topo da lista do projeto.
- As subtarefas ficam dentro da tarefa mãe, recolhidas: abaixo dela, uma linha **↳ N** com a cor do
  estado do grupo (rodando, senão falhou, senão concluída) abre e fecha a lista. A escolha fica em
  `av.sidebar`.
- Uma tarefa que **aguarda subtarefas** mostra quantas das diretas já acabaram (`3/10`), a barra e quantas rodam
  ou estão na fila, contando as tarefas carregadas.
- O filtro **Sua vez** mostra as tarefas principais para revisar, com entrega retida ou que falharam. Ele só
  tem número com **Contar subtarefas** desligado e sem **Só fixadas** nem etiqueta, que se somam a ele.
- Uma subtarefa cuja mãe não está carregada aparece solta, e **Tarefas · N** conta só as tarefas
  principais.
- Além do filtro de estado, **Só fixadas** e o **Filtro de etiquetas** restringem as tarefas de cada
  projeto (a escolha também fica em `av.sidebar`).
- As etiquetas das tarefas aparecem na lateral; a causa provável de uma falha também.
- A seção **Sessões** lista as sessões locais das CLIs (ver [Sessões locais](sessoes.md#na-lateral)).

O que a lateral mostra se ajusta em **Configurações → Lateral** (ver
[Configurações do app](../../referencia/configuracoes-do-app.md#lateral)).

## Menus de contexto

Clique com o botão direito no item que quer usar. Se a conversa A está aberta, clicar com o
botão direito na tarefa B e escolher **Fixar no topo da lateral** fixa B e mantém A aberta.
No cabeçalho de projeto também dá para usar o botão ⋯ ou focar o nome e pressionar
`Shift+F10`. Use as setas para escolher e `Esc` para fechar.

| Onde clicar | Ações disponíveis conforme o estado do item |
| --- | --- |
| Projeto na lateral | Visão geral, conversa, delegar, abrir editor ou terminal, copiar caminho e remover com confirmação. Uma pasta fora dos projetos oferece cadastro. |
| Tarefa na lateral ou título na tabela e na conversa | Abrir, editar e reenviar, fixar, baixar a conversa, reenviar como nova, cancelar ou excluir. O menu pede confirmação para cancelar ou excluir, inclusive quando há subtarefas. |
| Sessão na lateral | Abrir, baixar a conversa, retomar no terminal quando há pasta e copiar o ID. |
| Arquivo na árvore, na lista de alterações ou na aba | Abrir, copiar caminho relativo, referenciar no chat, pedir ao agent ou fechar a aba. Fechar com rascunho mantém a confirmação. |
| Mensagem ou código | Copiar e abrir uma tarefa com o texto preenchido. Em uma conversa editável, **Citar na resposta** acrescenta a mensagem ao rascunho sem enviar. Uma seleção parcial mantém o menu nativo. |
| Quadro | No título, mudar a visão. Na visão Trabalho, abrir o cartão, copiar o ID ou criar um item a partir de uma coluna vazia. Em Execuções, a linha compartilha as ações do botão ⋯. |
| Work item ou serviço | Abrir o mesmo menu de ações da linha, inclusive mudar o estado na origem ou iniciar, parar e reiniciar um serviço. |
| Bot | Pedir ao bot, editar ou agendar. |
| Faixa de ferramentas | Mover, maximizar, restaurar, destacar ou ocultar a janela, conforme o modo. |
| Aba do painel inferior | Maximizar, restaurar ou fechar. Fechar uma aba de terminal encerra o processo. |
| Cabeçalho do terminal | Copiar o caminho, colar, limpar ou encerrar. Dentro do terminal e do editor de código continuam valendo os controles próprios de cada um. |

Os [plugins habilitados](../../referencia/extensoes.md) podem acrescentar opções. Ações de
mensagem mostram o trecho para revisão antes do envio ao plugin.

## Cabeçalho e título da janela

- As contagens do cabeçalho (em execução, concluídas, com falha), dos filtros da lateral e do título da
  janela contam só as tarefas principais, não as subtarefas que os agents delegaram: um pedido que
  delegou a outros dois agents conta uma vez. **Contar subtarefas** (Configurações → Geral) soma as
  subtarefas também.
- **Em execução**, no cabeçalho, no título da janela e na Home, é o que saiu da fila e não acabou: rodando,
  aguardando subtarefas ou com entrega retida. A dica do cabeçalho e a Home dizem quantas estão em cada espera.
- O título da janela mostra quantas tarefas estão em execução e quantas falharam desde a última vez que você
  olhou, por exemplo `(2 ▶ · 1 ✕) agent-vision` (desligue em **Configurações → Geral → Contagem no
  título da janela**).
- O cabeçalho soma o que as tarefas e as sessões locais das CLIs consumiram hoje (fuso local), pelo
  momento de cada turno, como a tela **Uso**: uma tarefa criada ontem e retomada hoje entra com o que
  gastou hoje. O valor se atualiza a cada turno que muda o custo de uma tarefa e segue
  **Configurações → Geral → Custo mostrado**, por exemplo `US$ 1,23 hoje` (desligue em **Configurações → Geral → Gasto de hoje no cabeçalho**).
- O sino é o **Não perturbe** (ver [Notificações](notificacoes.md#não-perturbe)).
- Também ficam no cabeçalho **Ao vivo**, **Uso**, a busca (paleta de comandos), o botão do painel
  inferior e **Chats e terminais**.

## Janelas de ferramentas

O layout é ajustável e fica salvo no navegador (`av.layout.*`). Como numa IDE, as **janelas de
ferramentas** ficam em volta da tela atual:

| Janela | O que é | Atalho |
| --- | --- | --- |
| **Projetos** | a lateral | `Alt+1` (ou `[`) |
| **Chats e terminais** | o [painel inferior](painel-inferior.md) | `Alt+2` (ou `Ctrl+J`) |
| **Ajuda** | o assistente do [code-index](../integracoes/code-index.md) | `Alt+3` |
| **Serviços** | ver [Serviços](../servicos.md) | `Alt+4` |
| **Work items** | ver [Azure DevOps](../integracoes/azure-devops.md) | `Alt+5` |

- Cada janela fica numa posição (esquerda, direita ou embaixo), com um botão nas faixas das bordas da
  tela. Clicar no botão abre e fecha. O botão da janela aberta ganha uma borda na cor de destaque.
  Passe o mouse ou navegue até um botão com o teclado para ver o nome da ferramenta e seu atalho.
  O botão de **Serviços** mostra quantos serviços estão rodando em todos os projetos.
- Arrastar o botão para outra faixa, ou **Mover para** no menu ⋮ da janela, muda a posição.
- Uma janela por posição aparece de cada vez, e a largura (ou altura) de cada uma fica salva.
- O menu ⋮ também tem **Ocupar a tela** (a janela toma o lugar da tela atual, que continua aberta por
  baixo), **Flutuar**/**Encaixar** (a Ajuda) e **Ocultar**.
- Abrir ou fechar uma janela nunca recarrega a tela atual.
- `Shift+Esc` esconde a janela em foco; `Esc` devolve o foco à tela atual (e fecha a Ajuda flutuante);
  `Ctrl+Shift+F12` esconde todas e, de novo, restaura.
- **Restaurar o layout padrão das janelas** fica na [paleta de comandos](atalhos-e-paleta.md).
- As faixas somem em **Configurações → Aparência → Barras das janelas de ferramentas**; os botões do
  cabeçalho e os atalhos continuam valendo.
- O estado das janelas fica em `av.layout.windows`; os tamanhos, em `av.layout.workbench*`.

Os atalhos mudam em **Configurações → Atalhos** (ver [Atalhos e paleta](atalhos-e-paleta.md)).

## Primeiros passos

Na primeira abertura (sem projetos, sem tarefas), o app abre o **assistente de configuração**,
um modal no centro da tela com o app esmaecido atrás. São seis passos, e todo passo pode ser pulado:

1. **Idioma, tema e avisos**: as mesmas linhas de **Configurações** para o idioma, o modo (claro, escuro ou do
   sistema), o tema e os [avisos de fim de tarefa](notificacoes.md) (ligar, onde avisar, **Pedir permissão** do
   sistema com o estado dela e **Testar notificação**). Tudo vale na hora, inclusive o idioma do próprio
   assistente, e é o único passo que funciona sem o daemon.
2. **Agents**: um cartão por CLI (Claude Code, Codex, Oh My Pi), com o caminho, a versão, as contas do
   Claude Code e o login de cada uma. A CLI ausente mostra como instalar. O login vem do comando de status da
   própria CLI (`claude auth status`, `codex login status`), conferido quando um passo precisa dele (e guardado
   por alguns minutos) ou em **Conferir de novo**; o Oh My Pi não tem esse comando, então mostra só binário e
   versão. Com mais de uma conta do Claude Code, o passo dá o apelido de cada uma e escolhe a **Conta com que o
   Delegar começa** (as mesmas peças de [Configurações → Contas](contas.md)).
3. **Projeto**: o mesmo cadastro do **Adicionar projeto**, mais as pastas onde as CLIs já têm sessões e que
   ainda não são projetos (só o caminho, as CLIs e a data da última sessão). Cadastrada a pasta, o assistente
   mostra o que o daemon vê nela: se é repositório git, se tem `AGENTS.md` ou `CLAUDE.md` e se tem remoto do
   GitHub ou do Azure DevOps.
4. **Como você delega**: agent padrão (só entre as CLIs encontradas, cada uma com **Com login** ou **Sem
   login**), autonomia padrão e **Isolar as tarefas numa worktree**. Grava nas mesmas preferências de
   **Configurações → Tarefas**. Se o agent padrão está sem login e outro tem, o passo já começa com o que tem.
   Embaixo, os **Presets prontos** que o daemon criou na primeira subida (nome, agent e para que servem), com
   **Gerenciar presets**.
5. **Ligações** (opcional): ligar as CLIs ao agent-vision, importar os servidores MCP delas como conexões e o
   estado do `gh` e do `az` para os work items. Nada acontece sem clique. Sem a CLI `av` no `PATH` do daemon
   (o caso comum com o daemon embutido do app), o bloco explica como instalá-la e tem **Conferir de novo**.
6. **Primeira tarefa**: pedidos prontos só leitura que abrem o Delegar preenchido com o projeto do passo 3,
   ou **Escrever o meu**. **Quem faz** escolhe o agent padrão ou um dos presets. Se a CLI disse que o agent
   escolhido está sem login, o passo avisa antes, com o comando de login e **Ir ao passo Agents**; login não
   conferido ou CLI sem comando de status não geram aviso. Delegar conclui o assistente.

**Com o daemon fora do ar** na primeira abertura, o assistente abre assim mesmo: o primeiro passo funciona, e
os outros mostram o endereço, o que fazer no seu caso (app desktop ou navegador; ver
[Daemon e app](../../comecar/daemon-e-app.md)) e seguem sozinhos quando a conexão volta. Quem já concluiu ou
fechou o assistente, ou já viu projetos e tarefas nesta sessão, não o vê abrir só porque o daemon parou.

**Fechar o assistente** o dispensa. Ele volta pela paleta (**Abrir o assistente de configuração**) e por
**Configurações → Geral → Assistente de configuração**. Concluído ou dispensado, o guia **Primeiros passos**
da visão geral lista o que ficou pendente, também os passos opcionais pulados (ligar as CLIs, importar
conexões), cada um com o atalho para o passo dele, até você escondê-lo. Idioma, tema e avisos sempre têm um
valor e não entram no guia. O estado do assistente é preferência do app (`av.setup`).

## Configurações → Sistema

A aba **Sistema** é só leitura: mostra cada CLI encontrada com a versão (ou o erro, quando ela não
responde) e os valores em uso das variáveis do daemon. Detalhes em
[Configurações do app](../../referencia/configuracoes-do-app.md#sistema).

## Wayland e NVIDIA

O WebKitGTK pode derrubar a janela com
`Error 71 (Protocol error) dispatching to Wayland display`. A causa é o renderizador DMA-BUF com a
sincronização explícita do driver NVIDIA.

- Com o driver NVIDIA (`/proc/driver/nvidia`), o app define `__NV_DISABLE_EXPLICIT_SYNC=1` e mantém o
  DMA-BUF, o caminho rápido de renderização.
- Com outros drivers, define `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
- Valores que você já tenha no ambiente têm a vez. `WEBKIT_DISABLE_DMABUF_RENDERER=1` resolve o erro em
  qualquer driver, mas em monitores de alta frequência a janela fica visivelmente mais lenta.
