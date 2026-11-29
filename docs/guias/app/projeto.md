# Visão do projeto

A **visão do projeto** (`#/projects/<id>`, pelo menu `…` do projeto na lateral ou pela paleta de
comandos) junta num lugar o estado de um projeto e as configurações que valem para as tarefas dele.

## O que a tela mostra

- O estado do git, quantas tarefas rodam, aguardam revisão e falharam, e o custo dos últimos 30 dias.
- As tarefas ativas e as terminadas há pouco, as sessões locais e os modelos de tarefa ligados ao
  projeto, com atalhos para o quadro e para delegar ali.
- **Commits recentes**: o histórico da branch atual, marcando os commits que vieram de tarefas
  mescladas, com link para cada tarefa.
- O resumo do GitHub (CI, PRs e issues), quando o projeto tem remote GitHub (ver
  [GitHub](../integracoes/github.md)), e a seção do code-index, quando configurado (ver
  [code-index](../integracoes/code-index.md)).
- O editor de arquivos do projeto (ver [Arquivos da tarefa](../arquivos-da-tarefa.md)).
- **Panorama**: o trabalho do projeto num período, em standup, changelog ou relatório, e a chave que
  recusa provedor externo nos resumos (ver [Diário](diario.md#panorama-do-projeto)).

## Saúde do projeto

O bloco **Saúde do projeto** responde como os agents estão indo ali, em 7, 30 ou 90 dias (a escolha fica
em `av.projectHealth.period`):

- tarefas, taxa de sucesso (concluídas ÷ terminadas), custo total, custo médio por tarefa concluída e
  duração mediana, cada um com uma seta que compara com o período anterior de mesmo tamanho (verde
  quando melhorou, vermelha quando piorou);
- o custo por dia num minigráfico;
- uma tabela por agent e modelo (tarefas, sucesso, custo e duração mediana), ordenável por coluna;
- as **Falhas recentes**, até cinco, com a causa provável quando o daemon a reconheceu.

Tarefas e custo vêm de `GET /api/stats/usage` e cobrem o período inteiro; sucesso, duração e falhas
usam as tarefas já carregadas no app. **Copiar em Markdown** leva os números e a tabela por agent e
modelo para colar num status ou numa issue.

## Pergunta rápida sobre o projeto

**Pergunta rápida sobre o projeto** manda a pergunta como tarefa só leitura para o agent padrão (o do
projeto, se houver) e mostra a resposta ali mesmo quando ela fica pronta.

## Padrões ao delegar

**Padrões ao delegar** guarda o preset, o agent, a autonomia e se isola em worktree para aquele
projeto. O [Delegar tarefa](delegar.md) preenche isso ao escolher o projeto (por cima das preferências
do app), e ainda dá para mudar antes de enviar.

### Teto de gasto diário

O mesmo formulário tem o **Teto de gasto diário (US$)** do projeto: quando as tarefas dentro da pasta
dele, mais o [diário](diario.md#gasto-do-diário) do projeto (falas, resumos e panoramas), gastarem isso
nas últimas 24 h, os envios novos do usuário para o projeto são recusados.

- Vale junto com o teto global `AV_MAX_DAILY_COST` (ver [Ambiente](../../referencia/ambiente.md)).
- Subtarefas seguem o teto da árvore (ver [Orquestração](../orquestracao.md)).
- Vai junto na exportação de configuração (ver [Presets e modelos](../presets-e-modelos.md#exportar-e-importar)).

Mais sobre tetos e custo em [Custos e limites](../../conceitos/custos-e-limites.md).

## Instruções do projeto

**Instruções do projeto** guarda um contexto fixo (como um `AGENTS.md` do app: ferramentas, comandos de
teste, convenções) que o daemon acrescenta às instruções de sistema de toda tarefa nova daquele
projeto, junto com as do preset. Como as do preset, elas são copiadas no envio: editar não muda as
tarefas que já existem.

## Pausar, Parar tudo e outras ações

- **Pausar** segura as tarefas novas daquele projeto na fila (o cartão diz "o projeto está pausado")
  até você **Retomar**. As que já rodam seguem até o fim, e subtarefas delegadas por agents não param.
  **Começar agora**, na tela de uma tarefa pausada, roda-a mesmo assim (ver
  [Tela da tarefa](tarefa.md#começar-agora)).
- **Parar tudo** cancela de uma vez as tarefas rodando ou na fila daquele projeto (com as subtarefas).
  Na paleta de comandos, **Parar todas as tarefas** faz o mesmo para todos os projetos. Os dois pedem
  confirmação, e as worktrees ficam para revisar.
- **Exportar tarefas (CSV)** baixa as tarefas do projeto numa planilha (id, data, estado, agent,
  modelo, função, prompt, custo, duração, branch, etiquetas); em português, com `;` e vírgula decimal.
- **Abrir no editor** abre a pasta do projeto no seu editor (ver
  [Tela da tarefa](tarefa.md#abrir-no-editor)).

## Fila por projeto

Com `AV_MAX_RUNNING=N`, cada projeto (ou pasta fora de projetos) roda no máximo N tarefas do usuário ao
mesmo tempo; as outras ficam em **Na fila** até uma vaga abrir, na ordem de envio, e podem ser
canceladas enquanto esperam. Subtarefas delegadas por agents não entram na fila (elas seguem os limites
de orquestração). O valor em uso aparece em **Configurações → Sistema**. A ordem das esperas está em
[Ciclo da tarefa](../../conceitos/ciclo-da-tarefa.md#esperas-antes-de-abrir-a-cli).
