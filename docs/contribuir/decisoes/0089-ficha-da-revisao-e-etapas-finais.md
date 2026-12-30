# 0089. Ficha da revisão e etapas finais que rodam sozinhas

- **Estado:** aceita e implementada (altera a [0044](0044-verificacao-por-execucao-e-desfechos.md) e a
  [0046](0046-perfis-e-etapas-de-orquestracao.md))
- **Data:** 2026-12-30

## Contexto

O veredito de uma revisão era a última linha da resposta. Qualquer palavra depois do `AV_APPROVED` virava reprovação, e os achados
eram só texto: o app não sabia listar, contar nem dizer o que falta consertar.

Nos perfis (0046), a etapa final marcada como **Automático** nunca abria: só o clique a rodava. E o perfil escolhido no envio ia
apenas como instrução ao agent, então o plano aparecia com o perfil Padrão, sem as etapas.

## Decisão

1. **A ficha é uma ferramenta** (`finish_review`), entregue só a quem revisa a worktree de outra tarefa. O daemon confere os campos
   e responde o que falta no mesmo turno.
2. **Aprovar é sem problema grave nem médio.** Os leves são sugestões.
3. **A ficha vale mais que o texto.** Sem ela, a última linha continua valendo, para quem não alcança a ferramenta.
4. **A ficha é do turno.** Um turno novo do revisor pede outra. Ela fica em `plan_proofs`, com o tipo `form`.
5. **O perfil escolhido no envio vai para o plano na aprovação**, como cópia (meta `orchestration.profile`, só do token mestre).
6. **As etapas finais automáticas abrem quando o plano fica pronto:** entregas aceitas, objetivo em revisão ou aceito e coordenadora
   parada. Vão em ordem, uma por vez. A que falha obedece ao `on_failure`: para, pula ou tenta mais uma vez.
7. **Sem laço de fundo.** Quem as faz andar é o fim de um turno (o da coordenadora ou o da própria etapa) e os comandos do plano.

## Alternativas descartadas

- **JSON na resposta final**, como nos passos de workflow. A conversa do revisor viraria JSON, e corrigir pediria outro turno.
- **O formato de saída próprio de cada CLI.** No Claude Code ele é escolhido ao abrir o processo e prenderia a conversa com o revisor;
  as outras têm regras diferentes. Pode entrar depois, como reforço.
- **Trocar já as etapas finais por workflows.** É o próximo passo, e não muda quando elas abrem.

## Consequências

- Um perfil com etapa automática passa a gastar um turno de agent no fim de cada plano. Era o que a tela já dizia.
- O máximo em paralelo, as repetições e as correções de um perfil da pessoa valem no plano e já aparecem na prévia. Os dos perfis
  embutidos não: ali seguem os limites do daemon, que ela pode ter mudado. `AV_MAX_SUBTASKS` continua sendo o teto.
- Se o daemon parar entre o fim de uma etapa e a abertura da seguinte, a seguinte espera o próximo turno, o **Retomar** ou o clique.
