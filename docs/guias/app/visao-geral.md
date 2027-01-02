---
id: visao-geral
title: Início do app
title_en: App home
category: tutorial
order: 10
icon: House
routes: ["/"]
---

# Visão geral

Abra **Início** (`#/`) e procure **Sua atenção** no bloco **Agora**. Ali ficam os pedidos de aprovação
e outras pendências. Para deixar esse bloco mais à vista, abra [Personalizar](#personalizar).
A tela ajusta o número de colunas ao espaço entre os painéis.

## Blocos

- **Resumo do trabalho** mostra os totais de tarefas em execução e concluídas do cabeçalho e quantos
  itens aparecem em **Sua atenção**. Com o custo de hoje ligado, as barras mostram o gasto dos últimos
  sete dias, incluindo hoje. Passe o mouse para ver cada valor ou abra [Uso](uso.md).
- **Agora** reúne duas listas. As pendências e as execuções vêm do histórico inteiro, mesmo antes de carregar as páginas antigas, e incluem os chats. **Sua atenção** começa pelos [pedidos de aprovação](README.md#aguardando-você) e prioriza pedidos de permissão, falhas ainda sem reenvio,
  perguntas, entregas retidas, revisões e decisões de planejamento. **Ver pedido** e **Responder** abrem
  a tarefa. **Revisar** abre as mudanças da worktree, e a falha traz [o que a resolve](tarefa.md#falhas), como **Reenviar** ou **Fazer login**.
  A lista começa com 20 itens; **Mostrar mais** traz os seguintes.
  Se tarefas de [outras máquinas](tarefa.md#tarefa-em-outra-máquina) esperam você, uma linha no alto diz quantas e leva a elas. Elas não entram nos totais
  nem em **Sua atenção**, que são deste computador.
  **Em andamento** mostra a fila e a atividade mais recente das outras tarefas, com acesso ao mural ao vivo.
- **Concluídas recentemente** mostra até cinco tarefas e conversas pelo horário de término, sem repetir as que
  aguardam revisão ou resposta. **Agents** aparece quando falta alguma CLI.
- **Perguntar** começa uma conversa na pasta escolhida e abre a [tela de chat](chat.md). Trocar entre
  **Perguntar** e **Delegar** mantém o texto. O botão de ajustes mostra as opções extras do modo ativo.
- **Delegar** envia um pedido direto da visão geral (`Ctrl+Enter`), com o agent e a autonomia
  padrão das Configurações, no último projeto usado (o seletor ao lado troca o projeto). Em **Mais opções**, **Delegar tarefa** abre o diálogo completo
  ([Delegar tarefa](delegar.md)) já com o pedido digitado e o projeto escolhido, e limpa o campo do pedido
  rápido.
- Em **Desempenho dos agents**, alterne entre **Agents** e **Modelos** para comparar, nos últimos 30 dias, a taxa **Sem falha**, o custo médio e o tempo médio por
  tarefa de cada agent e dos cinco modelos mais usados. A taxa é a parte das tarefas não canceladas que
  não falhou: as canceladas ficam fora da conta (a linha mostra quantas foram) e o aceite da entrega não
  entra. Com todas canceladas, a taxa fica em traço.
- **Limites do plano**: ver abaixo.
- **Mensagens pendentes entre agents**: ver abaixo.
- **Repositórios**: o estado do CI, dos pull requests e das issues dos projetos (ver abaixo).
- **Bots e agendamentos**: ver abaixo.
- **Primeiros passos**: o que ficou pendente do assistente de configuração (CLI, projeto, padrões de
  delegação, ligar as CLIs e importar conexões, que são opcionais, e a primeira tarefa), cada linha com o
  atalho para o passo dele e **Abrir o assistente**. Idioma, tema e avisos não entram: sempre têm um valor.
  Some quando tudo está feito ou ao escondê-lo (ver
  [App desktop](README.md#primeiros-passos)).

## Limites do plano

O bloco mostra o uso das janelas de 5 horas e semanal dos planos por assinatura e quando cada uma
renova (`GET /api/limits`). A mesma informação aparece na tela [Uso](uso.md).

- De onde vêm as leituras (stream do Claude Code, sessão do Codex, statusline) está em
  [Custos e limites](../../conceitos/custos-e-limites.md#limites-do-plano).
- Com mais de uma conta do Claude Code, cada conta tem o próprio cartão, com o nome da pasta ou o
  apelido (ver [Contas do Claude Code](contas.md)).
- Fora das tarefas, a sessão só registra o limite quando bloqueia: o Claude Code entrega a porcentagem
  do plano só ao statusline. Para trazer essa porcentagem ao app, veja [Statusline](../statusline.md).

O [Delegar](delegar.md#avisos-antes-de-enviar) avisa quando o agent escolhido passou da porcentagem
de **Avisar dos limites do plano** (Configurações → Trabalho → Acompanhamento) ou já está bloqueado.

## Mensagens pendentes entre agents

Lista as mensagens entre sessões que falharam, não chegaram ou chegaram sem ser lidas
(`GET /api/comms/pending`), dos últimos dias escolhidos em **Configurações → Trabalho → Acompanhamento → Mensagens
pendentes entre agents** (1, 3, 7 ou 30; padrão 7). Cada linha abre a sessão de quem enviou. Ver
[Comunicação entre agents](comunicacao.md).

## Repositórios

O bloco **Repositórios** mostra o estado do CI da branch padrão, pull requests e issues dos projetos
cadastrados cujo provedor resume o repositório, como o GitHub e o Azure DevOps. Cada um desses projetos também tem um resumo na própria
[visão do projeto](projeto.md).

- Por padrão, o bloco mostra só repositórios que precisam de atenção, com os erros de consulta sempre
  visíveis. Embaixo, uma linha diz quantos repositórios sem pendências ficaram ocultos, com
  **Mostrar todos**; com todos à mostra, **Só o que pede atenção** volta ao filtro.
- O app verifica atualizações a cada 5 minutos.
- Em **Configurações → Integrações**, dá para desligar o filtro do bloco (**Mostrar só repositórios
  que precisam de atenção**) e escolher um intervalo de 1, 5, 10, 15 ou 30 minutos para a visão geral e
  a tela do projeto (**Intervalo de atualização dos repositórios**).

Se a consulta falhar por falta de autenticação, a mensagem diz o comando de login. Um servidor próprio da
empresa precisa estar na configuração do provedor, como a do [GitHub](../integracoes/github.md#configuração).

## Bots e agendamentos

Recolhido, o bloco mostra o próximo agendamento e quanto falta. Aberto, acompanha os [bots](bots.md) e os [agendamentos](agendamentos.md) sem sair da visão geral:

- **Próximos agendamentos**: os três ligados que rodam primeiro, cada um com o rosto do alvo (o avatar do bot
  ou do preset, ou a pasta do projeto), a recorrência em frase e quanto falta ("em 20 min"). O nome abre
  **Agendamentos**.
- **Execuções de bots**: as que estão rodando e as três últimas que terminaram, com o avatar do bot, o estado
  ao vivo e o link da tarefa. Saem das tarefas que o app já carregou; o total rodando, no título, vem do resumo
  dos bots.
- **Pedir a um bot…** e **Novo agendamento** abrem os diálogos de sempre.

Sem nenhum bot nem agendamento, o bloco explica o que é um bot e oferece **Novo bot**.

## Resumo

**Resumo** monta em Markdown o que os agents fizeram hoje, ontem ou nos últimos 7 dias: totais
(tarefas, concluídas, falhas, custo) e, por projeto, uma lista de tarefas com o agent e a primeira
linha do resultado, pronta para copiar num status ou na daily. O seletor de projeto deixa só um deles. Os chats começados no período entram junto, e o total diz
quantos são.

A aba **Notas de versão** lista só as tarefas mescladas no período, por projeto, com o commit de cada
uma. Vale a hora do merge, mesmo que a tarefa tenha terminado antes; nas mescladas por uma versão que não guardava essa hora,
vale o fim da tarefa. **Baixar arquivo .md** salva o texto que está na tela, das duas abas.

## Personalizar

Arraste os blocos entre o topo, a coluna principal e a lateral ou altere a visibilidade de cada
um. **Sua atenção** e **Em andamento** se movem juntas no bloco **Agora**.

- Com o mouse, arraste o bloco.
- Pelo teclado, Espaço pega, as setas movem e Espaço solta.
- **Restaurar padrão** volta ao original.

O arranjo fica no navegador (`av.layout.*`).
