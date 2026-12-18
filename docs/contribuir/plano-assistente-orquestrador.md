# Plano de evolução do Assistente para orquestração autônoma

As etapas 1 a 5.5 usam a conversa do [Assistente](../guias/app/assistente.md), o cartão de aprovação e
a execução coordenadora do planejamento. A [verificação integrada](../guias/app/backlog.md#verificação-integrada) depende de isolamento e autorização da suíte pelo usuário. As etapas seguintes são propostas. Os modos abaixo descrevem
a evolução pretendida e não alteram os níveis atuais do Assistente.

## Experiência desejada

O usuário pede “Implemente login com Google, revise e deixe pronto para testar”. O Assistente identifica o projeto, verifica se já existe trabalho equivalente, explicita o escopo e pergunta apenas por decisões que mudam a entrega. Com autorização para executar, cria ou reutiliza o plano, coordena especialistas, verifica a entrega integrada e volta com evidências, custo, pendências e instruções de teste. Se faltar uma credencial, informa onde configurá-la sem pedir o segredo no chat. Continua o que puder em paralelo.

A unidade de acompanhamento é um **objetivo** vinculado a um projeto, com uma conversa de origem e uma execução coordenadora por vez. O usuário pode fechar a interface, acompanhar pelo quadro ou voltar à conversa. Com o daemon embutido, sair do app encerra os processos. A continuidade nesse caso depende da recuperação na próxima inicialização.

## Decisões de arquitetura propostas

- Usar o Assistente principal no chat. Uma passagem explícita da Ajuda e do Assistente de planejamento fica para a evolução da interface. Preservar as permissões de leitura das conversas de origem. Transferir só o pedido, as referências escolhidas e o rascunho relevante. Reutilizar o modo Coordenado e o preset configurado para features.
- O modelo propõe decomposição, responsáveis, correções e síntese. O daemon decide se cada ação ainda é permitida a partir de dados persistidos. A continuidade deve funcionar mesmo quando a sessão da CLI expirar.
- O backlog continua dono das dependências, critérios e aceites. Tarefas continuam donas de turnos, custos, entregas e worktrees. Um objetivo referencia esses registros por ID e guarda apenas a política autorizada, a versão do plano, a coordenação vigente e os motivos de pausa ou encerramento.
- Implementar a autonomia por projeto primeiro. A visão global agrega objetivos autorizados. Operar em outro projeto exige vínculo e autorização próprios. A ferramenta de uma tarefa continua restrita à sua árvore.
- Não manter um modelo rodando em espera. Usar entregas e eventos para acordar a coordenação. Reconciliar o estado persistido na subida, em eventos perdidos e nos prazos de supervisão.

## O que reaproveitar

| Base atual | Aplicação | Lacuna a fechar |
|---|---|---|
| [Chat](../guias/app/chat.md), referências e [Delegar](../guias/app/delegar.md) | Entrada única, preset Tech lead e prévia | Ligar conversa, objetivo e execução sem reenviar manualmente o contexto |
| [Planejamento](../guias/app/backlog.md), work.rs e manager/work.rs | Itens, dependências, evidências e aceite | Criar um plano validado a partir do pedido e retomar após desbloqueio |
| [MCP](../guias/orquestracao.md), manager/delegation.rs e manager/deliveries.rs | Delegar, receber resultados, pedir ajustes, revisar e integrar | Evitar efeitos duplicados e supervisionar tentativas |
| [Limites](../conceitos/custos-e-limites.md), fila e estatísticas | Vagas, consumo e escolha de agentes | Orçamento agregado entre tentativas e reserva para revisão |
| Bots, agendamentos, vínculos e vigia de itens | Iniciar trabalho recorrente por política | Deduplicar a mesma demanda vinda de fontes distintas |
| Quadro, conversa, notificações e histórico de comunicação | Inspeção e intervenção | Mostrar a decisão atual, o motivo e a próxima ação |

## Política de autonomia

Separar a política do objetivo da autonomia de execução da CLI. A política nunca eleva permissões. Aplicar a interseção das permissões de projeto, preset, tarefa e ferramentas. Manter as restrições de `Ask` e usar `unattended` onde já exigido.

| Modo proposto | O que o Assistente pode fazer | Quando para |
|---|---|---|
| Planejar | Ler e propor mudanças em rascunho | Antes de salvar ou executar |
| Supervisionado, padrão inicial | Após confirmação do plano, delegar, revisar, corrigir e integrar em ambiente isolado | Mudança de escopo, exigência de aceite, conflito ou limite |
| Autônomo por projeto, opt-in | Iniciar e replanejar dentro de uma política previamente autorizada | Mesmas barreiras e qualquer ação fora da política |

Preservar o aceite humano obrigatório de itens e da feature. Publicação externa, deploy, alteração de credenciais, exclusão de trabalho e ampliação de permissões ficam fora da autorização padrão. Para garantir restrições também contra comandos diretos da CLI, validar o isolamento disponível por plataforma. Uma restrição no MCP não impede uma CLI com shell de agir por fora. Quando a política exigir uma garantia indisponível, recusar a execução desassistida e explicar o motivo.

## Sequência de implementação

### 1. Retomar uma feature existente sem intervenção extra

Começar com uma feature já planejada. Criar o vínculo persistente entre objetivo e coordenadora, com versão e registro de decisões. Extrair uma função pura que, dados os itens, execuções e entregas, determine se deve aguardar, solicitar decisão, retomar, bloquear ou encerrar. Reutilizar a entrega normal sempre que já houver um turno previsto.

- Após um aceite humano que libera dependências, retomar a coordenadora parada. Se a CLI confirmar a perda da sessão, reconstruir o contexto com IDs, critérios, evidências e pendências e registrar a sessão sucessora na mesma tarefa.
- Serializar decisões por objetivo. Gravar uma intenção com chave única por objetivo, versão, item, ação e tentativa. Associar o efeito à intenção e reconciliar antes de repetir. Usar as travas e os caminhos de turno existentes, inclusive `start_turn` e `close_turn`.
- Pausar impede novos despachos. Cancelar interrompe a árvore e impede retomadas tardias. Preservar worktrees e resultados para inspeção. Revalidar a versão quando o usuário editar o plano.

**Teste de saída.** A e B começam em paralelo. C depende do aceite de A. B termina enquanto A espera revisão. O usuário aceita A e o daemon reinicia durante a retomada. C começa uma única vez, sem outro clique. Repetir com cancelamento e confirmar que C não começa.

### 2. Passar do pedido ao plano executável

Reaproveitar o rascunho de planejamento do app e definir a validação autoritativa no core. Resolver referências a itens existentes, rejeitar ciclos, duplicatas, pais incompatíveis e vínculos fora do projeto. Exibir alterações propostas, critérios, dependências, presets, isolamento e limites. Salvar o plano autorizado em transação e iniciar pelo fluxo da etapa 1. Se o plano mudou durante a confirmação, apresentar a diferença.

**Teste de saída.** Um pedido no chat cria uma feature com duas tarefas independentes e uma dependente. Repetir o envio não duplica itens. Recusar a proposta mantém o backlog intacto. Ajuda e planejamento continuam sem delegação direta.

### 3. Supervisionar execução e recuperar falhas

Classificar falhas por código. Distinguir fila, espera de filhos, pergunta, aprovação, limite, indisponibilidade da CLI e interrupção. Silêncio isolado não comprova travamento. Usar sinais de processo, eventos e prazo configurável. Encaminhar perguntas ao coordenador quando a resposta já estiver no plano. Agrupar as restantes para o usuário.

- A [supervisão](../guias/app/backlog.md#supervisão-de-execuções) usa uma repetição por falha transitória e duas rodadas de correção por item, configuráveis. Parar antes se o mesmo erro persistir sem mudança de evidência. Só trocar de preset entre opções autorizadas, após encerrar a tentativa anterior e preservar seu trabalho.
- Verificar orçamento antes de iniciar ou retomar qualquer turno, incluindo revisão e recuperação. Somar tentativas anteriores e reservar capacidade para trabalhos simultâneos. Mostrar consumo sem medição como desconhecido. Avisar que turnos em andamento podem exceder uma estimativa quando a CLI não oferece limite rígido.

**Teste de saída.** Simular CLI indisponível, custo desconhecido, entrega retida, falta de vaga e espera por permissão. Nenhum cenário cria uma segunda execução concorrente do item ou uma sequência ilimitada de tentativas.

### 4. Verificar a entrega integrada

Usar `finish_work_item` para coletar evidências por critério. Para itens que pedem revisão técnica, acionar um revisor só leitura com `delegate(review)` sobre a worktree parada antes de integrar. Devolver achados por `send`. Associar revisão e testes à revisão exata do código, incluindo alterações sem commit. Invalidar evidências afetadas se o código mudar.

Integrar por `merge` na worktree da coordenação. Executar verificações autorizadas do projeto sobre o conjunto integrado. Se faltar isolamento, houver conflito ou não for possível verificar um critério obrigatório, apresentar o bloqueio. Separar “pronto para revisão” de “aceito”. Entregar resumo com critérios, resultados dos testes, alterações, riscos, custos e como reproduzir.

**Teste de saída.** Duas entregas passam separadamente e falham juntas. O objetivo permanece aberto, o coordenador pede correção e repete a verificação integrada antes de solicitar aceite.

### 5. Dar controle e visibilidade ao usuário

Disponibilizar pausa, retomada, cancelamento e motivo do bloqueio desde a etapa 1. Nesta etapa, consolidar no chat e no quadro a árvore de responsáveis, progresso por critério, custo, histórico de decisões e próxima ação. Permitir redirecionar trabalho e reduzir limites sem perder histórico. Usar o cache TanStack Query atualizado pelo WebSocket. Notificar por decisão necessária, risco de orçamento ou conclusão.

**Teste de saída.** Com duas janelas abertas, pausar em uma e editar o plano na outra. Ambas convergem para o estado do daemon, sem executar uma decisão obsoleta.

### 5.5. Destacar a orquestração

Oferecer Orquestrar no Início e Planejar com agents no Chat. Mostrar objetivo, tarefas aceitas, equipe, custo, intervenção necessária e decisões do daemon na conversa e no quadro. Reunir os planos do escopo na Central de orquestração, com filtros e acesso ao item correspondente.

**Teste de saída.** Iniciar pelo chat sem perder o rascunho, conferir a proposta e identificar uma redistribuição sem abrir os detalhes. Distinguir planos encerrados dos pendentes e voltar ao quadro pelo item.

### 6. Ativar trabalho contínuo por projeto

Reutilizar bots, agenda e vigias. Começar em simulação, mostrando o que seria iniciado e por quê. Só atuar sobre fontes, filtros e horários autorizados. Deduplicar por projeto, origem e versão da demanda. Respeitar pausa do projeto, limites por hora e ausência de disparo retroativo. Se um item já tiver responsável ativo, reportar a sobreposição.

**Teste de saída.** Um evento repetido e uma agenda simultânea para o mesmo item geram um objetivo. Reiniciar o daemon não dispara o backlog antigo. Desativar a política impede novas execuções.

**Estado.** Implementada para tarefas planejadas ([ADR 0045](decisoes/0045-trabalho-continuo-por-projeto.md)). Feature e épico continuam iniciando pelo assistente.

### 7. Melhorar escolha de agentes e memória

Começar com regras explicáveis por papel, disponibilidade, permissões, custo e preferência do projeto. Depois medir aceite na primeira revisão, retrabalho, duração e consumo por tipo de tarefa. Comparar perfis equivalentes e manter o preset escolhido pelo usuário quando a amostra for insuficiente. Guardar decisões reutilizáveis com origem, escopo e validade. Resumos do diário e ai-memory continuam sujeitos às configurações e autorizações existentes.

**Teste de saída.** O usuário consegue entender e substituir a escolha. Dados de outro projeto não entram no contexto sem autorização. Uma troca de modelo não altera silenciosamente o preset cadastrado.

## Entrega e validação

Cada etapa pode ser dividida em PRs de core, daemon e app, com uma entrega funcional por etapa. Registrar em ADR o vínculo entre objetivo e execução, a recuperação e a política de autorização antes de expandir a API. Usar migrações aditivas, tipos gerados, rotas com decisão explícita de escopo e configuração de execução protegida pelo token mestre. Manter a interface em português e inglês e atualizar as referências correspondentes.

Validar regras puras no core, integração com CLI falsa e reinícios sobre SQLite em disco, autorização no daemon e fluxos de interface com Vitest. Antes de liberar execução desassistida, repetir em repositório descartável com CLIs reais em Linux e Windows, incluindo falhas durante integração. Medir duplicações, retomadas sem intervenção, bloqueios sem explicação, custo por entrega aceita e regressões após integração. Exigir zero despachos duplicados ou fora de autorização nos cenários de falha. Comparar os demais indicadores com o modo Coordenado atual antes de mudar padrões.

**Primeira entrega útil** após as etapas 1 e 2, do pedido à execução supervisionada com retomada automática. **Piloto autônomo** após as etapas 3 a 5, limitado a objetivos explícitos em um projeto. **Operação contínua** após validar a etapa 6. A etapa 7 aprimora seleção e continuidade com dados reais.
