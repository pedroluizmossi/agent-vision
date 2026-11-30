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
| [Visão geral](visao-geral.md) | a tela inicial (`#/`): blocos, Delegar rápido, limites do plano, Resumo, Personalizar |
| [Delegar tarefa](delegar.md) | o diálogo de envio: modelo, esforço, agenda, encadeamento, tentativas, comparação |
| [Quadro](quadro.md) | colunas por estado, seleção em massa, filtros, faixas, board de work items, teclado |
| [Backlog do projeto](backlog.md) | épicos, features e tarefas; delegar uma tarefa, executar uma feature com um coordenador, revisão e aceite |
| [Planejamento no app](planejamento.md) | onde épicos, features e tarefas aparecem fora do backlog: lateral, execução, quadro, paleta, visão geral e uso |
| [Tela da tarefa](tarefa.md) | conversa, linha do tempo, detalhes, revisão do diff, mesclar, falhas, exportar |
| [Comunicação entre agents](comunicacao.md) | a aba **Comunicação** e as mensagens entre agents na conversa |
| [Todas as tarefas, Busca e Comparar](tarefas.md) | `#/tasks`, `#/search` e `#/compare` |
| [Mural ao vivo](ao-vivo.md) | `#/live`: tarefas, sessões, ajudantes e serviços rodando |
| [Diário](diario.md) | falas gravadas, resumo de tarefa e sessão, panorama do projeto, modelo de resumo |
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
  tela. Clicar no botão abre e fecha.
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

Na primeira abertura, o guia **Primeiros passos** (na visão geral) mostra as CLIs encontradas e leva a
cadastrar um projeto e a delegar a primeira tarefa. Ele some quando tudo foi feito ou ao fechá-lo.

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
