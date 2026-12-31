# 0045. Trabalho contínuo por projeto

- **Estado:** revogada. Registro histórico de uma funcionalidade removida.
- **Data:** 2026-12-18
- **Motivo da remoção:** ninguém usava, e os agendamentos e os gatilhos de bot já disparam workflows sozinhos
  ([0092](0092-workflows-que-rodam-sozinhos.md)).

## Contexto

Com a coordenação persistente ([0041](0041-retomada-da-coordenacao.md) a
[0044](0044-verificacao-por-execucao-e-desfechos.md)), toda execução planejada ainda começa por um clique. A
etapa 6 do [plano do assistente](../plano-assistente-orquestrador.md) pede que o daemon inicie trabalho sozinho,
sem perder o que torna o agent-vision confiável: nada roda fora do que o usuário autorizou, nada dispara pelo
passado e uma demanda nunca vira duas execuções.

## Decisão

**Política por projeto, desligada por padrão.** `work_continuous` guarda, por projeto, o modo (`off`, `simulate`,
`active`), o preset que executa, as fontes autorizadas (`local` ou o id do provedor do item), os dias, o
horário local, o teto por hora e o tempo de espera. Só o token mestre lê e grava
(`/api/projects/{project_id}/work/continuous`, sem linha em `scopes.rs`).

**A decisão é pura e tem motivo.** `continuous::plan` recebe a política, a hora local e os itens em aberto, e
devolve, para cada um, se inicia e por quê. A simulação e o modo ativo usam a mesma função: a simulação só não
executa. O teto do daemon é o dos bots (`AV_BOT_RUNS_PER_HOUR`), sem variável nova.

**Uma demanda, um objetivo.** A chave é projeto + origem + versão. A origem é o vínculo externo do item ou o
próprio item. A versão é um resumo do pedido (tipo, título, descrição, critérios, dependências), não a revisão
do item: o item andar, falhar ou ser reaberto não cria demanda nova, e editar o pedido cria.
`work_continuous_seen` guarda cada chave com o desfecho. O evento (item criado, editado ou trazido) só registra
`observed`. Quem abre é o relógio, sob `claims` do projeto: a troca de `observed` por `started` é a mesma
gravação que autoriza, e o envio leva o `client_ref` `continuous:{item}:{versão}`.

**Nada retroativo.** Sair de `off`, ou autorizar uma fonte, grava `baseline` para todo item daquelas fontes que
já existe. Como a tabela está no banco, reiniciar o daemon não dispara o backlog.

**Um caminho por demanda externa.** Um item de fora pode chegar também a um bot pelo gatilho `work_item_added`
([0034](0034-bots-genericos-vinculos-e-agendamentos.md)), que abre uma tarefa com o `client_ref`
`bot:{bot}:{gatilho}:item:{chave}`. A chave é `{provedor}:{id}:{lugar}` (o lugar é um hash do repositório ou da
organização, porque o mesmo número em outro repositório é outro item), ou um hash dos três. As chaves gravadas antes,
sem o lugar, continuam reconhecidas pelo endereço do item. O trabalho contínuo não inicia
o item cujo vínculo já tem uma execução assim (motivo `automation`), e o gatilho pula o item que o trabalho contínuo
já iniciou (`started`), deixando a linha no histórico do bot. Os dois usam o mesmo teto por hora; sem essa regra,
a mesma demanda gastaria duas vezes.

**Assentar antes de iniciar.** Uma versão só inicia depois de `quiet_secs` (padrão 120) sem mudar.

**A execução é a tarefa comum do item** (`submit_with` com `work_id`), com `meta` `continuous.*`, que só o
daemon grava. A autonomia é a do preset sem `ask`, limitada a `edit` e ao teto de delegação do projeto. Daí em
diante valem as regras de sempre: critérios, suíte do projeto, revisão e aceite do usuário.

**Reaproveita o relógio dos agendamentos.** `Manager::continuous_tick` roda na mesma volta de 15 segundos.
Não há processo, fila nem modelo em espera.

## Consequências

- Só tarefas iniciam sozinhas. Abrir a coordenadora de uma feature exige a conversa do assistente e a
  aprovação do plano, e isso continua manual.
- O trabalho contínuo age sobre o que já está no plano. Trazer itens de fora continua sendo a política de
  sincronização ou um clique: ligar o trabalho contínuo não importa nada.
- Uma abertura que falha fica `failed` e não se repete. O usuário edita o item (versão nova) ou executa à mão.
- A execução aberta gasta do plano do usuário sem um clique. O teto por hora, a janela e a simulação são o
  controle, e o modo ativo exige o token mestre.
- A demanda que muda com alguém trabalhando nela não abre segunda execução: a tela mostra a sobreposição e a
  decisão fica com o usuário.
- Com `AV_SCHEDULES=0` o trabalho contínuo não roda.

## Alternativas descartadas

- **Um bot por projeto com gatilho de item novo.** Os bots já disparam por item novo de um board, mas a
  execução de bot não responde por um item planejado: não passa por critérios, suíte nem aceite.
- **Usar a revisão do item como versão.** A revisão muda quando o item espera, é reaberto ou falha, e isso
  reabriria execuções em laço.
- **Iniciar no próprio evento.** Criar um item abriria a execução com o pedido pela metade, e o evento roda
  dentro de chamadas que seguram outras travas.
