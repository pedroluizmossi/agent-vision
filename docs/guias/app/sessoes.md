---
id: sessoes
title_en: Local sessions
category: conversations
order: 40
icon: History
routes: ["/sessions", "/sessions/$agent/$sessionId"]
---

# Sessões locais

As conversas que você teve com o Claude Code, o Codex e o Oh My Pi fora do app, nos projetos
cadastrados. O daemon só lê o histórico das CLIs; o app deixa ler, buscar, exportar, continuar e abrir
essas sessões no terminal (`#/sessions/<agent>/<id>`).

## Claude Desktop

Uma conversa do Claude Desktop aparece com o selo **Claude Desktop** quando o Claude Code
grava o histórico local em um projeto cadastrado e o identificador e a pasta da sessão
coincidem com os metadados do Desktop. O título do Desktop, quando disponível, passa a valer
na lateral, na busca, na própria sessão e no [Ao vivo](ao-vivo.md). Passe o mouse sobre o selo
para conferir o modelo, o esforço e se a conversa está arquivada.

O daemon consulta em modo de leitura a pasta `Claude/claude-code-sessions` na configuração
do usuário (`$XDG_CONFIG_HOME` ou `~/.config` no Linux e `%APPDATA%` no Windows).
Esse formato é interno do Claude. Se faltar o arquivo ou o formato mudar, a sessão continua
disponível com os dados da CLI. A associação preserva os critérios de atividade do mural.

Conversas executadas só na nuvem ficam fora do histórico local. Para acompanhar uma nova
conversa de projeto, escolha **Work locally** no Claude e use uma pasta cadastrada no agent-vision.

## Na lateral

A seção **Sessões** da lateral lista as sessões dos projetos cadastrados (ver
[App desktop](README.md#projetos)).

- Em **Configurações → Lateral → Sessões locais na lateral**, dá para esconder as sessões sem uso há
  mais de 7, 30 ou 90 dias. A sessão aberta continua visível e a busca ainda encontra as escondidas.
- As sessões das próprias tarefas do av (e as sessões filhas delas) não aparecem em **Sessões**, porque a
  tarefa já está na lista. **Sessões das tarefas do av** (Configurações → Lateral) as mostra, com um selo
  **Tarefa** que abre a tarefa dona.
- **Sessões ativas** (Configurações → Lateral) diz o que conta como sessão ativa: **Terminal aberto ou
  uso recente** (histórico alterado nos últimos 5 minutos, como uma sessão aberta em outro terminal) ou
  **Só terminal aberto**.
- Os subagents de uma sessão não aparecem na lista: o uso deles soma na sessão que os criou (ver
  [Custos e limites](../../conceitos/custos-e-limites.md#gravado-no-fim-do-turno)).

## Ler a conversa

Selecione uma sessão para ler a conversa e expandir as chamadas de ferramenta. As mensagens trocadas
com outros agents aparecem como mensagens do agent, e a aba **Comunicação** mostra a árvore e o fio de
mensagens (ver [Comunicação entre agents](comunicacao.md)).

O botão **Arquivos** da sessão abre a pasta do projeto: a aba **Alterados** mostra o que mudou desde o
último commit (com arquivos novos) e **Todos** navega pela pasta. Os arquivos abrem no mesmo editor da
tarefa, dividindo a tela com a conversa da sessão.

Para buscar no texto das sessões, use a [Busca](tarefas.md#sessões-locais).

## Detalhes da sessão

O painel à direita (o botão no cabeçalho abre e fecha; o app lembra a escolha) tem as seções dos
[detalhes do chat](chat.md#detalhes-da-conversa) no que a sessão tem:

- **Ambiente**: a pasta, o branch da pasta, a última atividade e o id da sessão.
- **Modelos e custo**: o que o daemon indexou do histórico: modelos, custo (com o gasto e o equivalente em API),
  tokens, mensagens, chamadas de ferramenta (e os erros), duração e plano.
- **Alterações**: os arquivos que a conversa mudou, contados pelo que o agent mandou às ferramentas, e o estado do
  git da pasta.
- **Servidores**: os [serviços](../servicos.md) do projeto, com os mesmos controles.

Contexto, ferramentas, subtarefas e notas são de tarefa e não aparecem; **Continuar sessão** cria a tarefa que os tem.

## Exportar

**Exportar**, numa sessão local, copia ou baixa a conversa dela em Markdown, no mesmo formato das
tarefas.

## Continuar sessão

**Continuar sessão**, numa sessão local de um projeto cadastrado, retoma aquela sessão (`--resume`) com
uma nova instrução, na pasta da sessão e sem worktree, de um destes jeitos:

- como **chat do painel**: abre embaixo, sem sair da tela (ver [Painel inferior](painel-inferior.md));
- como **tarefa** do quadro.

A escolha fica lembrada. Daí em diante é uma tarefa como as outras: ao vivo, com custo, mensagens e
notificações (o chat pode ser promovido a tarefa depois). Continuar uma sessão do Claude Code usa a
conta dela (ver [Contas do Claude Code](contas.md)).

## Continuar com outro agent

Quando a sessão parou (acabou a cota, o login venceu), **Continuar com outro agent** segue a conversa noutra CLI. Fica
no menu `…` da sessão, no menu da tarefa ou do chat parado e no aviso de falha por limite de uso ou login. No diálogo,
**Continuar com** escolhe a CLI: a mesma retoma a sessão; outra começa uma conversa nova que recebe, como contexto, o
pedido original, os arquivos que a sessão tocou e as últimas mensagens (até 20 mil caracteres). A outra CLI não abre a
sessão anterior: ela deve conferir os arquivos antes de supor o que foi feito. A conversa nova mostra no topo de qual
sessão veio, com o link. O porquê está na [ADR 0049](../../contribuir/decisoes/0049-continuar-com-outro-agent.md).

## Abrir no terminal

**Abrir no terminal** abre a TUI interativa do agent na pasta da sessão, retomando a conversa. Ver
[Terminais](terminais.md).
