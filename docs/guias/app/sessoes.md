---
id: sessoes
title_en: Local sessions
category: conversations
order: 40
icon: History
routes: ["/sessions", "/sessions/$agent/$sessionId"]
---

# Sessões locais

Para retomar uma conversa iniciada fora do app, localize o projeto [na lateral](#na-lateral)
e escolha a sessão. Você pode [responder no app](#responder-à-sessão), [abrir no terminal](#abrir-no-terminal)
ou [exportar](#exportar). O daemon lê os históricos locais do Claude Code, Codex e Oh My Pi nos projetos cadastrados
(`#/sessions/<agent>/<id>`).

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

- Uma sessão do Claude Code aparece com o nome que você deu a ela na CLI ou, sem ele, com o título que a CLI
  gerou. Sem nenhum dos dois, vale o começo do primeiro pedido.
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
com outros agents aparecem como mensagens do agent, as referências e os contextos que foram com um pedido ficam em
[linhas embaixo dele](chat.md#o-que-foi-com-a-mensagem), e a aba **Comunicação** mostra a árvore e o fio de
mensagens (ver [Comunicação entre agents](comunicacao.md)). A conversa abre no fim e, ao voltar a ela, na mensagem em que você
parou. Um arquivo do projeto citado na resposta abre ao lado.

O botão **Arquivos** da sessão abre o [Explorador de arquivos](../arquivos-da-tarefa.md#explorador-de-arquivos) ou, sem ele
ligado, os plugins da [Loja](loja.md#plugins). O que mudou desde o último commit está em **Alterações**, nos
[detalhes da sessão](#detalhes-da-sessão). Os arquivos abrem no editor do centro, ao lado da conversa.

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

Contexto, ferramentas, subtarefas e notas aparecem depois que você [responde](#responder-à-sessão): a conversa vira um chat, que os tem.

## Exportar

No menu **Mais**, **Copiar como Markdown** e **Baixar arquivo .md** levam a conversa da sessão, no mesmo formato das
tarefas. Cada pedido diz quem o fez, e o que foi com ele aparece só pelo nome e pelo endereço.

## Responder à sessão

Escreva no campo embaixo da conversa e envie. O agent retoma a sessão (`--resume`) na pasta dela, e a conversa passa para o
[Chat](chat.md), com o nome da sessão: ao vivo, com custo, fila, notificações e tudo o que um chat tem. O campo aceita
anexos, `@` de arquivos e contexto, modelo, esforço e autonomia. O que você não enviou continua nele quando você volta.

- **Mostrar a conversa anterior**, no topo do chat, traz as mensagens de antes, lidas do histórico da CLI.
- Uma sessão do Claude Code continua na conta dela (ver [Contas do Claude Code](contas.md)).
- Se a sessão estiver aberta num terminal do app, trabalhando ou tiver se mexido há pouco, um aviso aparece acima do campo.
  Feche o terminal antes de responder: duas CLIs na mesma sessão misturam as respostas.
- A sessão que já é de uma conversa do app mostra **Abrir a conversa** no lugar do campo.
- A sessão de um subagente é só leitura.

## Continuar sessão

Para continuar a sessão como tarefa, e não como chat, use **Mais → Continuar sessão** e escolha **Tarefa** em **Continuar
em**. O diálogo também continua como **Chat**, e o destino escolhido fica lembrado. As duas rodam na pasta da sessão, sem
worktree.

## Continuar com outro agent

Quando a sessão parou (acabou a cota, o login venceu), **Continuar com outro agent** segue a conversa noutra CLI. Fica
no menu **Mais** da sessão, da tarefa e do chat parados, no menu do modelo da conversa e no aviso de falha por limite de uso ou login. No campo da sessão, a
escolha é a primeira da linha de baixo. **Continuar com** escolhe a CLI: a mesma retoma a sessão; outra começa uma conversa nova que recebe, como contexto, o
pedido original, os arquivos que a sessão tocou e as últimas mensagens (até 20 mil caracteres). A outra CLI não abre a
sessão anterior: ela deve conferir os arquivos antes de supor o que foi feito. A conversa nova mostra no topo de qual
sessão veio, com o link. O porquê está na [ADR 0049](../../contribuir/decisoes/0049-continuar-com-outro-agent.md).

Um comando em segundo plano não impede a troca: se a resposta falhou e só ele segura a conversa, o aviso de falha já aparece. **A troca não para o
comando.** Ele continua na mesma pasta, ligado à conversa original, que pode voltar a trabalhar quando ele acabar. Se não precisar dele, pare-o em
**Em segundo plano**, no painel de detalhes, antes de trocar. Com ele rodando, **Continuar com** só mostra as outras CLIs, porque a mesma abriria a
sessão duas vezes. Trocar também desmarca a [volta depois do limite](tarefa.md#continuar-quando-o-limite-renovar) da conversa original.

Enquanto o agent trabalha, a opção fica desligada no menu do modelo, com o motivo. Uma conversa em [worktree](../../conceitos/worktrees.md) também não troca de agent:
a sessão dela está numa pasta fora dos projetos, e a worktree continua sendo da conversa original.

## Abrir no terminal

**Abrir no terminal** abre a TUI interativa do agent na pasta da sessão, retomando a conversa. Ver
[Terminais](terminais.md).
