# Assistente

O assistente é o agent que cuida do próprio agent-vision para você: vê os projetos, os agents e as tarefas,
cadastra um projeto e delega trabalho a outros agents. Ele não edita arquivos nem roda comandos; quem mexe em
código é a tarefa que ele delega. As decisões estão no
[ADR 0039](../../contribuir/decisoes/0039-assistente-que-controla-o-agent-vision.md).

## Onde começa

No [chat](chat.md) novo, escolha **Assistente (sem projeto)** em **Onde o chat roda**. Sem nenhum projeto
cadastrado, o chat já abre com ele. **Quem responde** continua sendo a CLI que você escolher ali.

A conversa é um chat comum (custo, sessão viva, fila e continuação como os outros), numa pasta vazia do daemon
(`assistant`, ao lado do banco). O que a torna a conversa do assistente é uma marca que só o app grava: copiar o
preset **Assistente** para outra tarefa, ou ser subtarefa da conversa, não dá as ferramentas dele.

## O que ele faz

| Ferramenta | O que faz | Muda algo? |
|---|---|---|
| `projects`, `workspaces`, `presets` | Lista os projetos, os espaços de trabalho e os agents | não |
| `tasks`, `task`, `task_wait` | Lista as tarefas, abre uma e espera terminar | não |
| `project_add` | Cadastra uma pasta como projeto | sim |
| `task_delegate` | Cria uma tarefa num projeto, para outro agent executar | sim |

A tarefa que ele delega é uma tarefa sua, de topo: aparece no quadro do projeto, e a fila, a pausa e os tetos do
projeto valem. Ela nasce no máximo com autonomia `edit`. `full` só quando você pediu na conversa **e** gravou
`full` no teto dos terminais daquele projeto; um projeto que o próprio assistente acabou de cadastrar nunca roda
`full` sem você passar pela página dele.

## Níveis

O nível diz quanto ele faz sem perguntar. Vale para as ferramentas que mudam algo; ler nunca pergunta.

- **Total** (o padrão): a mudança executa e fica registrada na conversa.
- **Perguntar**: cada mudança vira um pedido acima do campo da conversa, com **Aprovar** e **Recusar**. O
  assistente recebe o resultado numa mensagem e continua dali.

O padrão fica em **Configurações → Autonomia → Assistente**. Cada conversa pode ter o seu, no seletor ao lado
de **Mudanças do assistente**; **Padrão** devolve a conversa ao nível das Configurações. O assistente não tem
ferramenta para mudar o nível.

Mesmo no nível total:

- **uma pasta fora da sua pasta de usuário, ou que não é um repositório git, pede o clique** antes de virar
  projeto;
- **há um teto de mudanças sem aprovação por hora**, por conversa (`AV_ASSISTANT_ACTIONS_PER_HOUR`, padrão 30).
  Acima dele a ferramenta recusa e diz por quê; o que você aprova não conta;
- ele não alcança o token mestre, conexões, plugins, o teto de autonomia dos projetos nem o próprio nível.

Um pedido sem resposta vence em 24 horas e não executa mais. Cada pedido tem um fim só: um segundo clique não
executa de novo.

## O registro

**Mudanças do assistente**, acima do campo da conversa, mostra o que espera você e, em **Histórico**, tudo o
que ele já fez ou tentou: `feito` (executou sem perguntar), `aprovado`, `recusado`, `falhou` e `venceu`. Passe o
ponteiro numa linha para ver o que a execução devolveu.

## O que ainda não faz

Esta é a primeira fase. Criar espaço de trabalho, preset, serviço e agendamento, mandar mensagem a uma tarefa,
cancelar e tudo o que não tem volta (remover projeto, apagar tarefas, mesclar worktree, abrir pull request) ainda
se faz pelo app. Chamar o assistente com `@assistente` de dentro de outra conversa também fica para depois.
