---
id: central
title: Central de guias
title_en: Guide library
category: start
order: 0
icon: Library
keywords: [documentação, ajuda, docs, help]
---

# Documentação do agent-vision

O agent-vision é um orquestrador local de agents de IA. Ele delega tarefas para as CLIs **Claude Code**
(`claude`), **Codex** (`codex`), **Oh My Pi** (`omp`) e **Antigravity** (`agy`), guarda tudo em SQLite e mostra o andamento ao vivo
pela CLI `av`, pela API HTTP/WebSocket e pelo app desktop.

<!-- av:interactive central -->

<!-- av:static -->
As páginas estão divididas pelo que você quer fazer: **começar** do zero, seguir um **guia** para uma
tarefa, consultar a **referência** ou entender os **conceitos** por trás. Quem vai mexer no código começa
em **Contribuir** e no [`AGENTS.md`](../AGENTS.md).
<!-- /av:static -->

## Começar

- [Instalação](comecar/instalacao.md): requisitos, compilar a CLI e o app, binários prontos, máquina sem tela.
- [Primeira tarefa](comecar/primeira-tarefa.md): do zero até uma tarefa concluída, pela CLI e pelo app.
- [Daemon e app](comecar/daemon-e-app.md): quem sobe o daemon, como ele sobe com o computador, o que continua quando você fecha o app, os logs, e só a UI no navegador.
- [Windows](comecar/windows.md): instalar e rodar no Windows nativo, e o que muda em relação ao Linux.

## Guias

### App desktop

- [Visão geral do app](guias/app/README.md): projetos, barra lateral, janelas de ferramentas, aba Sistema.
- [Visão geral (Início)](guias/app/visao-geral.md) · [Delegar tarefa](guias/app/delegar.md) ·
  [Quadro](guias/app/quadro.md) · [Tarefa](guias/app/tarefa.md) · [Comunicação entre agents](guias/app/comunicacao.md)
- [Todas as tarefas, Busca e Comparar](guias/app/tarefas.md) · [Ao vivo](guias/app/ao-vivo.md) ·
  [Projeto](guias/app/projeto.md) · [Sessões locais](guias/app/sessoes.md) · [Uso](guias/app/uso.md) ·
  [Bots](guias/app/bots.md) · [Workflows](guias/app/workflows.md) · [Agendamentos](guias/app/agendamentos.md) ·
  [Loja](guias/app/loja.md): temas, visuais, mascotes, plugins, servidores MCP, skills, presets e workflows
- [Chat](guias/app/chat.md) · [Assistente](guias/app/assistente.md) · [Terminais](guias/app/terminais.md) · [Painel inferior](guias/app/painel-inferior.md) ·
  [Contas do Claude Code](guias/app/contas.md) · [Notificações](guias/app/notificacoes.md) ·
  [Manutenção](guias/app/manutencao.md) · [Atualizar](guias/app/atualizar.md) · [Atalhos e paleta](guias/app/atalhos-e-paleta.md)

### Recursos

- [CLI `av`](guias/cli.md): os comandos organizados por fluxo de uso.
- [Presets](guias/presets-e-modelos.md)
- [Conexões e skills](guias/conexoes.md): servidores MCP e skills cadastrados uma vez no agent-vision, para
  as tarefas e para as sessões do terminal (`av mcp`).
- [Orquestração entre agents](guias/orquestracao.md): uma tarefa delegando subtarefas por MCP.
- [Níveis de modelo](guias/niveis-de-modelo.md): quem faz o trabalho leve, o médio e o difícil, para gastar menos.
- [Arquivos da tarefa](guias/arquivos-da-tarefa.md)
- [Serviços](guias/servicos.md): rodar e acompanhar os serviços dos projetos.
- [Statusline do Claude Code](guias/statusline.md)
- [Outras máquinas](guias/outras-maquinas.md): ligar outro computador a este daemon e ver como ele está.
- [Automação pela API](guias/automacao.md): um sistema externo com token com escopo, envio idempotente,
  `meta` e o feed de mudanças.
- [Plugins](guias/plugins.md): onde ficam, aprovação das permissões, quando rodam, estados e logs.
- [Escrever um plugin](guias/escrever-um-plugin.md): do `av plugin new` ao plugin ligado, com o SDK, o
  `check --run`, o `dev` e o `install`.

### Integrações

- [GitHub](guias/integracoes/github.md) · [Azure DevOps](guias/integracoes/azure-devops.md) ·
  [Fonte por plugin](guias/integracoes/fonte-por-plugin.md) ·
  [ai-memory](guias/integracoes/ai-memory.md) ·
  [Webhook](guias/integracoes/webhook.md) ·
  [Navegador](guias/integracoes/navegador.md)

## Operação e diagnóstico

- [Para agents](agents/README.md) · [Operações](agents/operacoes.md) · [Delegação](agents/delegacao.md) · [Validação](agents/validacao.md)
- [Diagnóstico e recuperação](agents/recuperacao-de-erros.md)

## Referência

- [CLI](referencia/cli.md) *(gerada)* · [Ferramentas MCP](referencia/mcp.md) *(gerada)* ·
  [Atalhos](referencia/atalhos.md) *(gerada)*
- [Painéis na conversa](referencia/paineis.md): o que o agent pode montar na resposta e como ligar.
- [API REST](referencia/api-rest.md) · [WebSocket](referencia/websocket.md)
- [Formato dos workflows](referencia/workflows.md): o YAML de cada passo, as referências e as condições
- [Plugins: manifesto e protocolo](referencia/plugins.md): o `plugin.toml`, o JSON-RPC, a ponte para a API,
  eventos, ferramentas e limites.
- [Provedores: as capacidades de um plugin](referencia/provedores.md): itens de trabalho, pull requests, estado dos
  repositórios, links e login do Git, e o que o plugin responde em cada uma.
- [Variáveis de ambiente](referencia/ambiente.md) · [Configurações do app](referencia/configuracoes-do-app.md)
- [Autonomia](referencia/autonomia.md) · [Compatibilidade entre as CLIs](referencia/paridade-entre-clis.md) ·
  [Suporte por linguagem](referencia/suporte-por-linguagem.md) *(gerada)* · [Consumo de memória e CPU](referencia/consumo-de-recursos.md)

## Conceitos

- [Arquitetura](conceitos/arquitetura.md): componentes, quem fala com quem e o caminho de uma tarefa.
- [Ciclo da tarefa](conceitos/ciclo-da-tarefa.md): estados, fila, agenda, pausa, revisão e tentativas.
- [Worktrees](conceitos/worktrees.md): tarefas isoladas, merge e limpeza.
- [Custos e limites](conceitos/custos-e-limites.md)
- [Armazenamento](conceitos/armazenamento.md): o banco do daemon e o que o app guarda.
- [Segurança](conceitos/seguranca.md): modelo de ameaça.

## Diagramas

Diagramas interativos gerados a partir do código, com links para os trechos que sustentam cada parte. Abra
[`diagramas/index.html`](diagramas/index.html) no navegador, a partir de um clone, para ver todos; a lista
está em [`diagramas/README.md`](diagramas/README.md).

- Arquitetura: [daemon](diagramas/arquitetura-do-daemon.html) · [app desktop](diagramas/arquitetura-do-app.html)
- Fluxos: [turno de uma tarefa](diagramas/turno-de-uma-tarefa.html) ·
  [delegação entre agents](diagramas/delegacao-entre-agents.html) · [uso e custo](diagramas/uso-e-custo.html)
- Estados: [ciclo da tarefa](diagramas/ciclo-da-tarefa.html) · [ciclo de um serviço](diagramas/ciclo-de-um-servico.html)

## Contribuir

- [Desenvolvimento](contribuir/desenvolvimento.md) · [Pull requests](contribuir/pull-requests.md) · [Testes](contribuir/testes.md) · [Release](contribuir/release.md) ·
  [Consumo de CPU e memória](contribuir/consumo-de-recursos.md) · [Medição das esperas](contribuir/medicao-das-esperas.md)
- [Pacotes visuais do Mundo](contribuir/pacotes-visuais.md)
- [Adicionar um agent](contribuir/adicionar-agent.md) ·
  [Adicionar um perfil de serviço](contribuir/adicionar-perfil-de-servico.md)
- [Decisões de arquitetura (ADRs)](contribuir/decisoes/README.md)

## Como manter esta documentação

Leia o [Guia de documentação](contribuir/documentacao.md) antes de alterar as páginas. Ele explica
onde registrar cada informação, como incorporar exemplos MDX ao Markdown e como validar a central no app.
