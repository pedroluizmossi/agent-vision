# Plano de remoções do agent-vision

O plano reúne os itens 1 a 10 da primeira rodada e os itens 12, 13, 15, 16, 20 e 21
da segunda rodada. A base inclui o merge do PR #104.

## 1. Preferências e terminal

- [x] **1. Favoritos das configurações.** Removidos a aba, as estrelas e a persistência. A busca continua disponível.
- [x] **2. Editor de shaders.** Removidos o editor, a validação de GLSL e os campos dos perfis.
- [x] **3. Shaders do terminal.** Removidos os efeitos, a conversão do formato antigo e o
  temporizador de estado. O xterm mantém o renderizador WebGL e a opção de ocupar a área inteira.

Validação em `app/` com `pnpm typecheck` e 67 testes de configurações, perfis, registro,
delegação pelo terminal e documentação. Falta conferir digitação, seleção, cópia,
redimensionamento e reconexão em um terminal real.

## 2. Documentação

- [x] **4. Simulações da documentação.** Removidos os roteiros do Chat, da criação de tarefas,
  da delegação, da revisão Git e da reconexão, além do modo de simulação do mapa.
  Permanecem as explicações em Markdown, os diagramas Mermaid, o mapa com métricas reais
  e os cinco blocos de comparação. Validação com 44 testes, verificação de tipos e build do app.

## 3. Narrador e resumos

- [x] **5. Voz do narrador Spark.** Removidas a síntese de fala, a reprodução e as preferências
  de voz. Os sons de notificação continuam disponíveis.
- [x] **6. Texto do narrador Spark.** Removidos o painel, a geração de texto, o canal de eventos
  exclusivo do narrador e as rotas do daemon. O mural continua acompanhando as tarefas.
- [x] **7. Panorama de projeto.** Removidos o painel, a estimativa, a geração e os pedidos de
  resumos ausentes.
- [x] **8. Resumo de sessão.** Removidos os controles, as estimativas e a coleta de evidências
  para resumos de sessões. O histórico e as estatísticas permanecem.

## 4. Edição manual

- [x] **9. Edição de código integrada.** O Monaco mostra o arquivo e os dois lados do diff em
  leitura. Foram removidos o salvamento, os rascunhos de código, os avisos de edição e os dois
  PUT de arquivo. Continuam disponíveis a árvore, a seleção de linhas, as referências no chat,
  os pedidos ao agent e a abertura no editor externo.

**Antes de atualizar**, copie os arquivos com edição pendente na versão anterior para outro
local. A nova versão não recupera os rascunhos de código. Veja [Arquivos da tarefa](docs/guias/arquivos-da-tarefa.md).

O teste do daemon cria uma worktree Git isolada, lê o mesmo caminho com conteúdos diferentes
no projeto e na tarefa e confere que as duas rotas recusam PUT. No app, os testes usam o
substituto do Monaco do projeto. A renderização real do realce não foi conferida manualmente.

## 5. Custos

- [x] **10. Tetos de gasto.** Removidos os bloqueios por tarefa, árvore, projeto, espaço, plano
  de execução e total diário, as reservas por turno, o saldo auxiliar dos espaços e os argumentos
  de orçamento das CLIs. Permanecem os custos e tokens registrados, os limites
  dos provedores e o controle de concorrência.

**Ao atualizar**, os tetos configurados deixam de bloquear gastos. Revise tarefas agendadas e
automações antes de iniciar o daemon. Entregas já retidas aguardam uma decisão do usuário.

Validação com CLI falsa, banco em disco reaberto com entrega retida, preset antigo, supervisão,
fila, sessão viva, delegação pelo terminal, histórico de uso, API, documentação, tipos gerados,
verificação de tipos e build do app. Os testes que usam contas reais ficaram desativados.

## 6. Segunda rodada

- [x] Remover a projeção de consumo e o orçamento da projeção. A tela Uso mantém os dados medidos.
- [x] Remover a avaliação de saúde do projeto. Os resultados das entregas continuam na página
  do projeto e em `av deliveries`.
- [x] Remover o histórico de mudanças e a ação de desfazer nas configurações.
- [x] Remover os perfis de configuração e a importação e exportação de preferências em JSON.
- [x] Remover o diário, os resumos de tarefas e a configuração do modelo de resumo.
  Os benchmarks mantêm a própria chave e o filtro de segredos continua em uso na publicação de PRs.
- [x] Remover o bot de documentação, a análise de lacunas e a revisão automática de documentação.
  Os bots genéricos mantêm os vínculos e os gatilhos de PR. A vigia usa `AV_BOT_PR_WATCH_SECS`.

As versões do daemon, da CLI e do app precisam ser atualizadas juntas. As rotas removidas
não têm aliases. Os dados antigos no disco não são apagados durante a atualização.
