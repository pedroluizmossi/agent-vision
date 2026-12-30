# 0046. Perfis e etapas extensíveis de orquestração

- **Estado:** aceita (as etapas finais mudam na [0089](0089-ficha-da-revisao-e-etapas-finais.md))
- **Data:** 2026-12-20

## Contexto

Com a coordenação de planos ([0041](0041-retomada-da-coordenacao.md) a [0044](0044-verificacao-por-execucao-e-desfechos.md)),
todo plano isolado seguia o mesmo ritual fixo: exigir autorização manual de suíte de testes no orquestrador,
revisão técnica e integração, com limites globais do daemon. Isso criava atrito em fluxos rápidos (como pular
o revisor ou aceitar entregas sem liberar suíte) e impedia o usuário de plugar etapas próprias ao final do
processo — por exemplo, um bot que abre um pull request com as evidências coletadas.

## Decisão

**Substituir o ritual fixo por perfis declarativos de orquestração (`OrchestrationProfile`).** Um perfil define
as políticas do plano (`isolated`, `max_parallel`, `retries`, `corrections`) e duas pipelines ordenadas de
etapas (`OrchestrationStage`):

1. **`per_task`:** etapas por entrega do plano (ex.: `implement`, `review`, `human_review`, `integrate`, ou
   etapas customizadas de `bot` / `preset`).
2. **`on_finish`:** etapas executadas após a conclusão das entregas do plano (ex.: disparar um bot cadastrado
   para abrir PR com evidências, atualizar documentação ou rodar uma auditoria).

**Três perfis embutidos e perfis customizados em `settings`.** O core fornece `fast` (*Rápido*, sem revisor),
`standard` (*Padrão*, com revisor técnico) e `strict` (*Rigoroso*, com revisor técnico e revisão humana). O
usuário pode duplicar ou criar perfis próprios via API (`/api/orchestration/profiles`, só token mestre),
plugar qualquer Bot ([0034](0034-bots-genericos-vinculos-e-agendamentos.md)) ou Preset existente como etapa e
configurar `gate` (`auto` ou `ask`) e `on_failure` (`block`, `retry` ou `skip`).

**Snapshot por plano em `plan_controls`.** Ao aplicar um perfil a um plano (`plan_command` com `action = "profile"`),
o daemon grava uma cópia do perfil no plano, preservando a imutabilidade de planos em andamento quando o perfil
é editado depois (como os presets na [0006](0006-tarefa-copia-preset-no-envio.md)). As execuções de etapas
`on_finish` ficam registradas em `plan_controls` (`finish_runs`), disparadas como tarefas comuns (`bot_run` ou
`submit`) com o contexto do plano (`{plan.title}`, `{plan.branch}`, `{plan.evidence}`, `{plan.items}`).

**Remoção da trava obrigatória de autorização de suíte.** Planos isolados continuam exigindo a integração das
worktrees das subtarefas na worktree do coordenador, mas não exigem mais autorização manual de suíte de testes
(`authorize`) para liberar a entrega ou o aceite do plano.

## Consequências

- O usuário escolhe entre fluxos rápidos (sem revisor), equilibrados ou rigorosos, e pode estender o ciclo de
  vida do plano com qualquer Bot ou Preset cadastrado.
- Etapas com efeito externo (como abrir PR, [0038](0038-pull-request-da-tarefa.md)) podem usar `gate: "ask"`
  para exigir o clique explícito do usuário na Central de Orquestração antes de rodar.
- A Central de Orquestração renderiza as etapas `on_finish` como nós conectados no Mapa Vivo do plano, com
  ações diretas de executar ou pular cada etapa.
- Rotas de gerenciamento de perfis (`/api/orchestration/profiles*`) ficam restritas ao token mestre (sem linha
  em `scopes.rs`).
