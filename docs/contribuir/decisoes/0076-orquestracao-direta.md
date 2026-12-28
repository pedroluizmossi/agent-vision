# 0076. Orquestração direta, em um chat só

- **Estado:** aceita
- **Data:** 2026-12-27
- **Complementa:** [0018](0018-feature-executada-por-um-coordenador.md), [0039](0039-assistente-que-controla-o-agent-vision.md) e [0046](0046-perfis-e-etapas-de-orquestracao.md)

## Contexto

**Orquestrar** e **Planejar com agents** abriam uma conversa do Assistente, que propunha o plano. A aprovação criava outra tarefa,
a coordenadora, como subtarefa dela. Para um pedido num projeto só, o usuário ficava com duas conversas: a de cima, com o plano, o
poder de mudar o agent-vision inteiro e nenhuma alteração para mostrar, e a de baixo, com o trabalho. A de cima parecia
encerrada, com zero alterações, enquanto a de baixo ainda trabalhava.

A coordenação (0018) já funciona numa tarefa sem mãe: quem executa uma feature pelo quadro é a raiz. Faltava a mesma conversa
poder propor o plano antes, sem receber para isso as ferramentas do Assistente (0039).

## Decisão

**Uma tarefa raiz com um papel próprio.** A meta `orchestration.role = "direct"` marca a orquestração direta. O namespace
`orchestration.*` é do daemon: só o token mestre o grava, e a marca não vale numa subtarefa. O projeto é o da pasta da tarefa,
fixo, e não vem de argumento nem de meta. O envio é recusado fora de um projeto cadastrado, com um item já ligado, com revisão ou
repetição automática, com um preset que não delega ou com o limite de níveis em zero.

**O poder continua sendo da conversa, e este é outro poder.** Ela recebe três ferramentas: `plan_propose`, `plan_proposal` e
`plan_revise`. Nenhuma outra ferramenta do Assistente a aceita, e o core confere o papel a cada chamada, não só ao entregar a
lista. O que ela alcança depois de aprovada é o que uma coordenadora já alcançava: as próprias subtarefas e os itens do plano.

**Há dois momentos, e a aprovação separa um do outro.**

| | Antes da aprovação | Depois |
| --- | --- | --- |
| Autonomia | `read_only`, imposta no envio e a cada turno | `full`, igual |
| Subtarefas | recusadas no core, por qualquer caminho | as da coordenação (0018) |
| Ferramentas | as três da proposta | as da coordenação |

Só leitura antes não é só para proteger a pasta: sem comandos, a CLI não alcança o daemon por fora das ferramentas para criar
tarefas ou aprovar o próprio plano. A recusa das subtarefas fica em `check_tree_room` e `can_delegate`, por onde passam a
delegação, o pedido a um bot e o `@assistente`; a revisão automática também não abre.

**A proposta é a mesma do Assistente.** Um pedido em `assistant_actions`, com a mesma prévia, edição, aceite por item, versão,
prazo e um fim só. Só o token mestre responde.

**Aprovar não cria tarefa.** Uma transação confere o plano de novo, grava os itens e liga o objetivo à própria conversa, que passa a
ser a execução dele. Em seguida ela recebe a mensagem que manda coordenar, pela fila da conversa, e continua na mesma sessão da CLI,
na mesma worktree. Se o turno da proposta ainda estiver aberto, a mensagem espera ele acabar. A mudança de autonomia faz a sessão viva
reabrir o processo, que é o que entrega as ferramentas novas nas quatro CLIs.

**Um plano por orquestração.** Uma execução responde por um item (0018). Outro objetivo é outra orquestração. Recusada ou vencida, a
proposta não gasta a vez: a conversa pode propor de novo.

**O Assistente segue como estava** para quem quer planejar em vários projetos ou deixar que ele cuide de mais de uma orquestração:
cada uma é uma subtarefa dele, e ele é o pai de todas. O que muda é o que a conversa dele mostra: o estado, as alterações e as
pendências de cada uma, sem aparecer como concluída enquanto alguma não terminou. O `status` gravado não muda (0021); a tela
deriva isso do estado dos planos.

## Relação com as decisões anteriores

- **0018:** a coordenação não muda. Muda quem pode virar coordenadora: também uma tarefa que já existe, pela aprovação do próprio
  plano. As regras de um item por execução, revisão e aceite valem sem alteração.
- **0039:** o Assistente continua sendo quem controla o agent-vision. A orquestração direta usa o registro e o cartão dos pedidos
  dele, não as ferramentas nem o nível.
- **0046:** perfis e etapas ficam presos à coordenadora, que agora pode ser a própria conversa. O perfil escolhido no chat segue
  indo como instrução.

## Alternativas descartadas

- **Dar a conversa do Assistente ao projeto** (`assistant.scope`). Traria as ferramentas de controle junto, e a regra passaria a ser
  uma lista de exceções.
- **Criar a tarefa só depois da aprovação**, com a proposta numa conversa temporária. Perderia a sessão em que o plano foi
  discutido, que é o que o pedido queria manter.
- **Autonomia `full` desde o começo**, com a proposta só pedida no texto. Um agent com terminal chega ao daemon, e a garantia de que
  nada abre antes da aprovação ficaria no prompt.
- **Um estado novo de tarefa para "esperando aprovação".** O pedido pendente já diz isso, e o `status` é o do trabalho (0021).

## Consequências

- Antes da aprovação a conversa não roda comandos: não executa testes nem consulta uma issue pelo `gh` para planejar. O que ela
  precisa saber de fora vai no pedido, como referência ou anexo. É a escolha conservadora desta decisão.
- A autonomia dessa conversa não muda pela barra de mensagem, como a do Assistente. O cartão mostra com qual ela vai coordenar.
- É preciso escolher o projeto antes de enviar. Quem quer que o agent descubra o projeto pede o plano ao Assistente.
- A worktree existe desde a proposta. Recusar o plano e abandonar a conversa deixa uma worktree sem mudanças para descartar. Fora de
  um repositório git com commits, a orquestração roda na pasta do projeto.
- Aceito o objetivo do plano, a conversa não recebe mais mensagens até ele ser reaberto, como toda execução de item.
- Conversas e coordenadoras criadas antes não têm a marca e continuam como eram. Nenhuma tabela muda.
