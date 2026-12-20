# 0025. Workspaces agrupam projetos, e a tarefa pertence à pasta de origem

- **Estado:** aceita, com a regra de vínculo único substituída pela [0036](0036-projetos-em-varios-workspaces.md)
- **Data:** 2026-12-01

## Contexto

Um produto pode ter o app, a API e o manual em pastas ou repositórios diferentes.
Hoje é preciso procurar cada projeto na lateral e repetir instruções e preferências.

## Decisão

Um **espaço de trabalho** (workspace) agrupa projetos e permite configurar uma vez o que
eles têm em comum. Um projeto pode participar de vários espaços ou continuar independente.
Cada tarefa continua rodando em uma única pasta, com as regras do projeto de origem.

## Consequências

Os quatro usos são **organizar**, **navegar**, **compartilhar padrões** e **consultar outro
projeto pelo `@`**. O escopo de navegação e as referências usam UUIDs estáveis desde a primeira
entrega. Nomes e caminhos de projetos podem mudar sem invalidar os vínculos.

### 1. Organização

Na lateral, o usuário cria o espaço **Loja** e reúne os projetos **App**, **API** e **Manual**.
Pode recolher o grupo ou abrir qualquer projeto diretamente. Os demais continuam disponíveis
em **Sem espaço de trabalho**. Quem não criar espaços mantém a lista atual.

Para usar **App** também em **Admin**, basta marcar o projeto existente. Os dois espaços
mostram o mesmo projeto, com as mesmas conversas, tarefas e arquivos. Remover de Admin
preserva o vínculo com Loja. Excluir um espaço preserva os projetos e o histórico.

### 2. Navegação

A lateral e a conversa usam um único filtro de projetos. Busca, quadro, atividade e uso
adotam o mesmo filtro. Trocar de espaço preserva rascunhos, tarefas em execução e o
projeto de destino da conversa aberta.

Estender `ProjectScope` no daemon e usar o equivalente tipado no app desde o início.

| Escopo | O que aparece |
| --- | --- |
| Todos (filtro ausente) | Visão atual, sem duplicar um projeto ou uma tarefa por vínculo |
| Workspace(UUID) | Projetos vinculados ao espaço |
| Project(UUID) | Um projeto específico |
| Unassigned | Projetos cadastrados sem vínculo com nenhum espaço |
| Outside | Tarefas fora de projetos cadastrados, como hoje |

O daemon aplica o escopo antes de contar e paginar. O app o inclui na chave das consultas.
Um UUID inexistente não amplia a consulta para todos.

### 3. Compartilhamento de padrões

Na página de Loja, o usuário pode definir uma instrução comum, como “escreva a documentação
em português”. Na página de API, pode acrescentar “atualize o OpenAPI”. Uma tarefa nova em
API recebe as duas instruções. Uma tarefa em App recebe apenas a primeira.

A página do projeto mostra de qual espaço vêm os padrões e permite restaurar um valor
herdado. Guardar apenas as escolhas locais. Para projetos em vários espaços, seguir a
[regra de herança da 0036](0036-projetos-em-varios-workspaces.md).

| Configuração | Regra |
| --- | --- |
| Instruções | Copiar no envio, primeiro as do espaço e depois as do projeto. |
| Agent, preset, autonomia e isolamento | Para cada padrão do Delegar, vale a escolha do projeto, depois a do espaço e por fim a do usuário. |
| Conexões e skills | Incluir a camada do espaço na união existente, sem duplicatas. Preservar a seleção explícita da tarefa, inclusive uma lista vazia. |
| Pausa | Basta o projeto ou qualquer espaço vinculado estar pausado. Retomar um espaço preserva as outras pausas. Subtarefas seguem a regra atual. |
| Gasto | Aplicar os tetos do projeto e de cada espaço vinculado nas últimas 24 horas. Contar cada lançamento uma vez no grupo, mesmo com pastas aninhadas. |

A escolha de projeto no app não muda o que a CLI ou o terminal recebem. O daemon resolve
os vínculos. Editar o espaço não reescreve instruções de tarefas existentes. Serviços, Git,
itens de trabalho e permissões de delegação do terminal continuam por projeto.

### 4. Contexto de outro projeto pelo `@`

Na conversa de **App**, o usuário escreve “Adapte o formulário ao contrato de `@API`”.
Ao selecionar **API** em **Projetos**, escolhe o README da raiz ou busca um arquivo, por
exemplo `docs/login.md`. O campo mostra **API · docs/login.md**, com o trecho para
revisar ou remover antes do envio. O agent recebe o trecho junto da mensagem e continua
trabalhando em **App**.

- Sugerir uma vez cada projeto que compartilhe ao menos um espaço com o destino.
  A seleção da lateral não concede acesso. Sem vínculo, manter o `@` atual. Digitar um nome
  sem escolher uma sugestão é texto comum.
- Reusar o [seletor de contexto](0035-seletor-de-contexto.md) e a rota existente
  `POST /api/projects/{id}/context`. A rota continua exclusiva do token mestre. O ID da rota é
  o destino. Estender `ContextRef` com `{ kind: "project_file", projectId: UUID, path: string }`.
  O UUID identifica o projeto de origem e o caminho é relativo. Consultar o índice só ao
  selecionar o projeto. Distinguir arquivos pela combinação do UUID com o caminho.
- Na prévia e no envio, o daemon confirma que ainda há um espaço comum e lê apenas o arquivo de texto
  escolhido, dentro da raiz cadastrada, sem seguir links nem atravessar outro projeto.
  Aplicar o filtro de segredos e os limites atuais de contexto. Identificar a origem,
  sinalizar cortes e tratar o trecho como dado não confiável.
- Se o arquivo mudar após a prévia, mostrar o trecho atualizado antes de enviar. Se faltar
  acesso, o arquivo sumir ou não restar espaço comum, conservar o rascunho e explicar
  como remover ou refazer a referência. Uma mensagem já enviada mantém a cópia enviada.

A referência vale só para a mensagem em edição. Após o envio, limpar a seleção.
Sem contexto fixado na conversa, orçamento de tokens ou contador de consumo no seletor.
Continuam valendo os limites técnicos de leitura e tamanho da rota.

A menção não concede acesso contínuo, escrita, ferramentas ou instruções do projeto
consultado. Tarefas, chats e Git citados pelo `@` mantêm as restrições atuais. Não há
varredura automática do repositório nem necessidade de abrir outra CLI.

### Como identificar o projeto

O daemon guarda na tarefa a pasta de origem (`origin_dir`) e procura o projeto cadastrado
mais específico que a contém. Um projeto aninhado tem vínculo próprio. O cliente não
escolhe a origem.

Por exemplo, se uma revisão roda em `/wt/av-aaaaaaaa/api` e a worktree veio de `/loja`,
a origem é `/loja/api`. Para identificar o projeto, trocar a raiz registrada da worktree
pela do repositório, preservando a subpasta. Repetir em worktrees encadeadas com limite
de profundidade. Para executar comandos e abrir arquivos, continuar usando `run_dir()`.

Aplicar a mesma regra a subtarefas, revisões e ferramentas do terminal. Na migração,
recuperar a origem pelos registros das worktrees quando possível e usar `cwd` nos dados
antigos sem origem conhecida. Preservar o histórico de uso já gravado.

### Persistência e acesso

Guardar os espaços no SQLite e os vínculos em `workspace_projects`, com chave composta
`(workspace_id, project_id)`. Ambos são UUIDs. Excluir o espaço e seus vínculos na mesma
transação. Atualizar um projeto por um cliente antigo preserva seus vínculos.

Usar os escopos de leitura e escrita de projetos. Exigir o token mestre para mudar o vínculo,
excluir o espaço ou alterar conexões, skills e a política de resumos locais. Agrupar projetos
não concede acesso a arquivos de outras pastas.

### Limite do recurso

Entregar juntos o cadastro, os vínculos múltiplos, o escopo centralizado e a lateral. Quando o vínculo
estiver disponível, priorizar o `@` na conversa antes de ampliar os filtros das demais telas.
Cada tarefa mantém um projeto principal. A execução e a fila continuam no Manager.
O editor mantém as abas e os rascunhos em `av.workspace`.
