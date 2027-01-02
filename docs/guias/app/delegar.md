---
id: delegar
title_en: Delegate a task
category: tutorial
order: 40
icon: Send
keywords: ["preferências", "sempre", "instruções gerais", "preferences", "custom instructions"]
---

# Delegar tarefa

Pressione `N` ou escolha **Novo trabalho → Delegar tarefa**. Você também pode abrir o diálogo pela
paleta ou por **Mais opções** no Delegar rápido da [visão geral](visao-geral.md).

Antes, [cadastre o projeto](README.md#projetos) e confira o login da CLI. Para isolar edições, ele precisa ser um repositório Git com commit.

1. Confira o projeto. Abra **Opções** e escolha o agent ou preset.
2. Descreva o resultado esperado. Por exemplo, peça “Localize os testes do login e explique o que cada um verifica”.
3. Em **Opções → Autonomia**, selecione **Somente leitura** para esse pedido. Depois clique em **Delegar**.
4. Acompanhe a resposta na [tela da tarefa](tarefa.md). Confira se ela cita os arquivos de teste e abra um deles para comparar.
   Se faltar contexto, continue a conversa ali.

Para um pedido que **edita arquivos**, use **Total** e diga também o limite e a conferência:

```text
Documente no README um comando de instalação que já existe no projeto.
Altere só o README. No fim, diga onde o comando está definido e o que você conferiu.
```

Escolha onde ele trabalha:

| Situação | Escolha | No fim |
| --- | --- | --- |
| Só perguntar ou investigar lendo arquivos | **Somente leitura** | leia a resposta; nenhum comando roda |
| Mudança pequena, com a pasta livre | **Direto**, com **Total** | as edições já estão na pasta do projeto |
| Conferir antes de entrar, ou vários agents ao mesmo tempo | **Isolar numa worktree** | a tarefa fica **Para revisar**, e você [mescla ou descarta](tarefa.md#revisar-mudanças) |
| Quer o parecer de outro agent | **Com revisão** | leia o parecer e o diff, e depois mescle ou descarte |
| Trabalho grande, com partes separadas | **Coordenado** | acompanhe as [subtarefas](../orquestracao.md) |

Uma worktree isola os arquivos e a branch, mas não limita o que o agent faz no computador: isso é a
[autonomia](../../referencia/autonomia.md).

Para anotar trabalho futuro sem executar nada, veja [Criar um item de trabalho](#criar-um-item-de-trabalho). Os presets estão em [Presets](../presets-e-modelos.md); escolher um item
de issue ou work item, em [GitHub](../integracoes/github.md) e [Azure DevOps](../integracoes/azure-devops.md).

## Modos

O diálogo abre curto: projeto, **Modo**, instruções e anexos. O modo preenche as opções de uma vez:

| Modo | O que faz | Precisa de |
| --- | --- | --- |
| **Direto** | um agent trabalha direto na pasta do projeto | |
| **Com revisão** | um agent trabalha numa worktree e o preset padrão de revisão confere o diff no fim; você mescla | repositório git com um commit e o preset |
| **Coordenado** | o preset coordenador divide o pedido e delega a outros agents | o preset de **Preset que executa features** (**Escolher no diálogo** usa o Tech lead) |

- O modo mostrado sai das opções. Se elas não batem com nenhum, aparece **Personalizado**. Um modo
  indisponível fica desligado, com o motivo embaixo.
- Trocar de modo não muda o padrão de worktree dos próximos pedidos. Sair do
  Coordenado volta o agent, o modelo e a autonomia aos padrões.
- **Com revisão** combina com **Mandar também para**: cada cópia é revisada.
- Um item planejado só oferece os modos que cabem nele: feature e épico, Coordenado; tarefa, Direto e Com
  revisão; tarefa que exige integração, só Com revisão. Em **Opções**, ainda dá para mudar à mão.
- **Opções** guarda o resto (preset, item, critérios, agent, execução, ferramentas, limites e prévia), com um
  resumo numa linha. Fechar não perde nada do que foi escolhido. Ela abre expandida ao editar e reenviar ou partir
  de um item. O que impede o envio aparece mesmo com ela fechada.
- Em **Configurações → Trabalho → Delegação**, **Modo padrão do Delegar** escolhe com qual ele abre (**Nenhum** fica com
  os seus padrões; padrão), **Isolar as tarefas numa worktree** decide se ele começa com a worktree ligada, e
  **Abrir o Delegar com as Opções expandidas** pula o resumo. Mudar a chave da worktree no Delegar vale só
  para aquele pedido. O modo padrão não vale em projeto com preset ou worktree nos próprios padrões.

## Padrões

- A CLI padrão fica em **Configurações → CLIs** e a autonomia em
  **Configurações → Trabalho → Delegação**. Os níveis estão em
  [Autonomia](../../referencia/autonomia.md).
- **Configurações → CLIs** → página da CLI → **Modelo padrão** escolhe o modelo que o Delegar já deixa
  preenchido para cada CLI; vazio usa o padrão da própria CLI. O agent e o modelo padrão ficam no daemon e valem também
  para chats, bots, agendamentos, workflows e o `av run`. Limpar o modelo no Delegar pede o padrão da CLI só naquele envio.
- Ao escolher o projeto, o Delegar preenche os **Padrões ao delegar** dele (preset, agent, autonomia,
  conta e isolar em worktree), por cima das preferências do app; dá para mudar antes de enviar (ver
  [Visão do projeto](projeto.md#padrões-ao-delegar)).

## Modelo e esforço

- As sugestões de modelo vêm da CLI selecionada, e o campo mostra o nome amigável do modelo (o ID
  aparece logo abaixo). No Oh My Pi, elas incluem o provedor (`provedor/modelo`).
- Você também pode digitar um ID manualmente ou deixar o campo vazio para usar o padrão da CLI.
- O **Esforço** lista os níveis de raciocínio que o modelo aceita, segundo a própria CLI. Ele vai para:

| CLI | Argumento |
| --- | --- |
| Claude Code | `--effort` |
| Codex | `-c model_reasoning_effort=…` |
| Oh My Pi | `--thinking=…` |
| Antigravity | `--effort` |

- O Antigravity lista um modelo para cada esforço (`gemini-4-neon-high`, `gemini-4-neon-low`). O agent-vision os junta num
  só (`gemini-4-neon`) e deixa o esforço no campo dele. Tarefas e presets com o ID antigo continuam valendo.

- Com mais de uma conta do Claude Code, o Delegar mostra o seletor **Conta do Claude Code** (ver
  [Contas do Claude Code](contas.md)).

## Instruções

- No campo **Instruções**, com o campo vazio, `↑` e `↓` percorrem os prompts das tarefas recentes (sem
  repetir e sem subtarefas). **Prompts recentes** lista os mesmos para escolher.
- O que você digitou e não enviou fica como rascunho, mesmo fechando o diálogo ou o app
  (`av.delegateDraft` no navegador), até ser enviado.
- **Anexar** guarda arquivos (de [qualquer tipo](tarefa.md#campo-da-conversa), até 8 de 10 MB) para a primeira mensagem; também dá
  para colar ou arrastar no campo. Na comparação, cada tarefa leva a própria cópia; o reenvio e a
  repetição diária levam os mesmos arquivos. Os anexos ficam enquanto o app estiver aberto, mesmo
  fechando o diálogo; **Editar e reenviar** começa sem eles.
- A estrela ao lado do prompt guarda o texto nos **Favoritos**. Eles ficam no daemon (tabela
  `settings`, até 50, `GET`/`PUT /api/prompts/favorites`); o menu **Favoritos** devolve o prompt ao
  campo. Na CLI, `av favorites`.
- Para citar um arquivo ou uma pasta, digite `@` no começo ou depois de um espaço, ou use o botão acima das
  **Instruções**. O seletor busca nos arquivos do projeto (no git, os rastreados e os novos que o
  `.gitignore` não esconde; fora dele, uma varredura que pula pastas ocultas e de dependências) e
  insere o caminho no texto, por exemplo `@app/src/api.ts` ou `@app/src/`. A lista de pastas vem desses
  arquivos, por isso pastas vazias ficam de fora. Citar uma pasta não anexa o conteúdo dela.
- **Critérios de aceite** (um por linha, opcional) vão para as instruções do agent, que deve terminar
  dizendo como atendeu cada um, e para a revisão automática, que confere critério por critério. A tela
  da tarefa mostra a lista. A revisão automática termina com um veredito (aprovou ou pediu mudanças),
  que aparece como aviso na conversa da tarefa revisada, com os problemas. A
  [ficha completa](backlog.md#ficha-da-revisão) fica na subtarefa de revisão; nada é reenviado ao agent sozinho.

## Preferências para os agents

O que você quer de todo agent, em qualquer projeto, fica em **Configurações → Trabalho → Delegação → Preferências para os agents**. Por exemplo: "PR sempre com
imagens de antes e depois" ou "Responda em português". Elas vão nas instruções de toda tarefa nova: chat, subtarefa, bot, agendamento e workflow também.

- São até 20, com até 300 caracteres cada. O pedido e as regras do projeto vêm antes, se disserem outra coisa.
- **Mudar a lista vale para as tarefas novas.** As que já existem ficam como estão, e o reenvio leva a lista de agora.
- **Para um projeto só**, use as [instruções do projeto](projeto.md#instruções-do-projeto).
- **Pelo [Assistente](assistente.md#preferências)**, peça "lembra que…". Ele mostra a frase, e só o seu clique a guarda. Na CLI, `av preferences`.
- Não escreva senhas nem tokens: o texto vai para todo agent, e o daemon recusa o que parece segredo.

A decisão está no [ADR 0108](../../contribuir/decisoes/0108-preferencias-em-toda-tarefa.md).

## Avisos antes de enviar

- Perto do botão **Delegar**, uma linha mostra quanto tarefas parecidas costumam custar e levar
  (mediana e percentil 90) e quantas foram concluídas. Com menos de três tarefas parecidas, a linha não
  aparece; o critério está em [Custos e limites](../../conceitos/custos-e-limites.md#estimativa-antes-de-delegar).
- Se o prompt repete uma tarefa do mesmo projeto que está na fila, rodando ou foi concluída nas
  últimas 24 h, um aviso com link para ela aparece acima do botão, sem impedir o envio. Desligue em
  **Configurações → Trabalho → Delegação → Avisar de pedido repetido no Delegar**.
- Se a tarefa vai escrever direto na pasta e outra tarefa ativa já escreve nela sem worktree, um aviso com
  link para a outra aparece, sem impedir o envio.
- Com o [daemon embutido](../../comecar/daemon-e-app.md#daemon-embutido-no-app) (a reserva que roda dentro do
  app e termina com ele), uma linha no rodapé lembra que fechar o app para as tarefas. Desligue em
  **Configurações → Trabalho → Delegação → Avisar no Delegar quando as tarefas param com o app**.
- O Delegar avisa quando o agent escolhido passou da porcentagem de **Avisar dos limites do plano**
  (Configurações → Trabalho → Acompanhamento; padrão 80%) ou já está bloqueado.
- **O que o agent vai receber**, no fim do Delegar, pede ao daemon a prévia do envio sem criar nada: as
  instruções de sistema finais (preset, critérios de aceite e instruções do projeto), as etiquetas
  automáticas e o comando da CLI com os argumentos.

## Execução

### Em outra máquina

Com uma [máquina ligada](../outras-maquinas.md) a este computador, **Máquina** aparece como o primeiro campo, com o estado de cada uma.
**Este computador** segue como sempre. Ao escolher outra, a tarefa roda lá, e o formulário passa a mostrar o que ela oferece:

- **Projeto**, **Agent**, **Conta**, **Modelo**, **Esforço** e **Preset** são os dela. Só aparecem os projetos que ela liberou.
- **Total** só vale no projeto que aceita acesso total. Nos outros, a autonomia fica em **Somente leitura**, com o motivo ao lado.
- **Isolar numa worktree** só vale em projeto com Git.
- Somem os anexos, as dependências, o agendamento, a comparação e o resto que depende de arquivos daqui: só o texto vai.

Por exemplo, escolha `servidor`, o projeto `site` e peça “Rode os testes do login e explique a falha”. A conversa abre aqui, com o
nome da máquina no cabeçalho ([Tarefa em outra máquina](tarefa.md#tarefa-em-outra-máquina)).

Com a máquina sem contato, o botão vira **Enviar e esperar**: a tarefa fica guardada aqui e sai sozinha quando ela voltar. As opções
são as últimas que ela contou, e se uma não existir mais a máquina recusa a tarefa e diz por quê. O app lembra a última máquina e o último projeto dela.

### Isolar numa worktree

**Isolar numa worktree** (ou `av run -w`) faz o agent trabalhar numa branch própria (`av/<id>`), numa
`git worktree` fora da pasta do projeto, para que vários agents não se atropelem. Exige um repositório
git com pelo menos um commit. As regras (o que vai junto, onde fica, como volta) estão em
[Worktrees](../../conceitos/worktrees.md); os botões de revisar e mesclar, em
[Tela da tarefa](tarefa.md#revisar-mudanças).

**Branch de partida** escolhe [de qual branch a worktree parte](../../conceitos/worktrees.md#escolher-a-branch-de-partida) e para onde o trabalho volta. Sem
mudar nada, é a aberta na pasta do projeto.

Com **Isolar numa worktree** ligado, **Revisar ao concluir com** escolhe um preset que revisa o diff
quando a tarefa conclui: o daemon cria uma subtarefa na mesma worktree, com a autonomia do preset, o pedido
original e o diff no prompt, e a resposta aparece na árvore de delegação da tarefa.

### Mandar também para (comparar agents)

Marque em **Mandar também para** as outras CLIs instaladas: o mesmo pedido vai para cada uma, todas
isoladas em worktrees (exige um repositório git com commit), e a [comparação](tarefas.md#comparar)
abre em seguida com todas. Os outros agents usam o seu modelo padrão para cada CLI, ou o da própria CLI. Se uma delas for recusada (um modelo
bloqueado, por exemplo), as outras seguem, e um aviso diz qual ficou de fora e por quê.

### Tempo máximo

**Tempo máximo** (também `av run --timeout 30m` e `timeout_secs` na API): passado esse tempo num turno,
a CLI é encerrada e a tarefa falha com o motivo. O padrão do Delegar fica em **Configurações → Trabalho → Delegação
→ Tempo máximo padrão** (sem limite, 15 min, 30 min, 1 h ou 2 h; padrão sem limite).

### Se falhar, tentar de novo

**Se falhar, tentar de novo** (1×, 2× ou 3×) reenvia sozinha a tarefa que falhar (não a cancelada),
como tarefa nova ligada à anterior, depois de uma espera que cresce a cada tentativa (`AV_RETRY_DELAY`;
ver [Ciclo da tarefa](../../conceitos/ciclo-da-tarefa.md#tentativa-automática)). Serve para falhas passageiras, como rede ou limite de
uso; a tela da tarefa mostra quantas tentativas ainda restam.

### Quando: agendar

Em **Quando**, **Agendar** guarda a tarefa na fila até a data e hora escolhidas (nos próximos 31 dias).

- **Repetir todo dia**: ao começar, a tarefa já agenda a próxima para o mesmo horário do dia seguinte.
- A tela da tarefa mostra para quando ela está agendada, e cancelar antes do horário não roda nada.
- O daemon precisa estar no ar. Se ele reiniciar, as agendadas que não começaram voltam a esperar (as
  outras que estavam na fila falham como interrompidas; ver
  [Ciclo da tarefa](../../conceitos/ciclo-da-tarefa.md#interrompidas-na-subida-do-daemon)).

### Começar depois de

**Começar depois de** encadeia a nova tarefa numa tarefa ativa do mesmo projeto: ela fica **Na fila**
até a anterior concluir e só então roda. Se a anterior falhar ou for cancelada, a nova é cancelada sem
rodar. A tela da tarefa mostra de quem ela depende. Reenviar uma tarefa encadeada não espera de novo.

## Etiquetas automáticas

As regras de **Configurações → Trabalho → Planejamento e quadro → Etiquetas automáticas** etiquetam as tarefas já no envio:

- Cada regra tem uma etiqueta e uma ou mais condições: o prompt contém um texto (**Prompt contém**), a
  pasta é de um projeto (**Projeto**), o agent é tal CLI (**Agent**). Todas as preenchidas precisam
  casar.
- O texto é comparado sem maiúsculas nem acentos.
- Valem só para as tarefas enviadas pelo usuário (inclusive reenvios), não para subtarefas.
- Ficam no daemon (`GET`/`PUT /api/label-rules`), até 50 regras.

As etiquetas em si estão em [Tela da tarefa](tarefa.md#etiquetas).

## Reaproveitar uma tarefa

- **Editar e reenviar**, numa tarefa parada, abre o **Delegar tarefa** preenchido com o prompt, agent,
  preset ou função, modelo, esforço, autonomia, projeto, issue, critérios de aceite, novas tentativas e tempo
  máximo da tarefa, para ajustar antes de enviar como tarefa nova. O agendamento e a espera
  por outra tarefa não vêm. O **Reenviar** continua mandando igual, sem abrir o diálogo.
- **Continuar em tarefa nova** (no menu **Mais** do cabeçalho, ao lado de **Reenviar como nova**), numa tarefa
  parada, abre o Delegar com um prompt que leva o pedido
  anterior, o resultado, a branch da worktree (se ainda aberta) e a lista de arquivos alterados, pronto
  para escrever o próximo passo.

## Criar um item de trabalho

Para registrar trabalho futuro sem executar a CLI, escolha **Novo trabalho → Novo item de trabalho**.

Na criação e na edição, o painel **Insights do item** acima dos campos acompanha o rascunho e mostra
lacunas, vínculos, títulos parecidos, andamento dos filhos e totais das execuções disponíveis, conforme o tipo do item.

No formulário do item, **Assistente de planejamento** permite conversar com um agent em modo só
leitura. Escolha o agent, o modelo e o esforço antes da primeira mensagem. O campo de modelo começa
com o padrão do agent em **Configurações → CLIs** ou usa o padrão da CLI se a configuração estiver
vazia. Com mais de uma conta do Claude Code, há também o seletor da [conta](contas.md#com-que-conta-uma-tarefa-roda). Trocar de agent restaura o modelo padrão e limpa o esforço. Após o envio, o cabeçalho exibe o
agent e o modelo da conversa. Cada mensagem continua a mesma sessão e inclui o rascunho atual, com
as edições manuais feitas desde a mensagem anterior. Use **Anexar arquivo**, arraste um arquivo para
a caixa de mensagem ou cole uma imagem para dar contexto ao agent.

Em uma tarefa, o agent sugere mudanças para a própria tarefa. Em uma feature, pode propor várias
tarefas; em um épico, pode propor features com suas tarefas. Em **Novos itens filhos**, adicione,
edite ou remova esses rascunhos, mesmo sem usar o assistente. Filhos que já estão no backlog não
são substituídos.

As sugestões só entram no rascunho quando você as aplica. Se o campo mudou desde o envio, uma
proposta antiga não o substitui. **Salvar item de trabalho** grava o item e seus novos filhos de
uma vez, sem delegar execuções nem publicar o backlog. A conversa usa a CLI selecionada e pode
consumir o plano ou gerar custo. Ao fechar o formulário, a conversa continua no histórico de chats.
