# 0037. Os serviços do projeto também rodam na worktree da tarefa

- **Data:** 2026-12-14
- **Estado:** aceita

## Contexto

Uma tarefa isolada trabalha numa worktree fora da pasta do projeto, mas os serviços só rodavam na pasta do
projeto ([0032](0032-servicos-e-segundo-plano-na-conversa.md)). O agent compilava e testava, e não tinha como
subir o servidor do código que acabou de mudar; o usuário só via o resultado depois de mesclar. Subir pela
pasta do projeto mostraria o código errado e mexeria no que o usuário tem de pé, então a tarefa na worktree
ficava sem as ferramentas de subir, reiniciar e parar.

Rodar o mesmo comando em dois lugares esbarra em duas coisas fixas no cadastro: a porta e o lugar dos dados.
Duas cópias do mesmo servidor disputam a porta, e duas cópias do agent-vision disputariam o mesmo banco.

## Decisão

1. **O serviço é o mesmo; o que muda é onde ele roda.** Nada é cadastrado por tarefa. A execução da tarefa usa
   a configuração do projeto, na pasta do projeto **dentro da worktree** (`Manager::task_services`), ao lado da
   execução do projeto e das de outras tarefas. Cada execução tem a própria chave em memória (`service::run_id`).
2. **Porta e dados entram por marcas**, nos valores das variáveis de ambiente e na URL de saúde
   (`av_core::service_vars`): `{port}` e `{port.<nome>}` (a porta deste serviço e a de outro do projeto), com a
   porta que vale na pasta do projeto depois de `:` (`{port:1420}`), e `{data}` (uma pasta do daemon por projeto
   e por tarefa). O `env_file` não é expandido: é conteúdo do projeto, que um agent edita, e entra como está. Na tarefa, o daemon escolhe uma porta livre e a guarda para o par (tarefa, serviço) enquanto a
   worktree existir.
3. **As marcas nunca entram no texto do comando.** O comando é shell do usuário e lê a variável
   (`vite --port $PORT`); assim a regra do `shell.rs` continua valendo, e o mesmo cadastro serve ao POSIX e ao
   PowerShell.
4. **A tarefa isolada opera a execução dela.** Com a worktree aberta, `services`, `service_logs`,
   `service_start`, `service_restart` e `service_stop` valem para a execução da tarefa; a do projeto não é
   listada nem tocada por ela. A tarefa só leitura continua sem as três de controle, e a `ask` continua pedindo
   aprovação.
5. **A execução acaba com a worktree.** Encerrar ou apagar a tarefa, mesclar ou descartar a worktree param a
   execução, soltam as portas e apagam a pasta de dados dela. Sobras de um daemon que caiu são varridas na subida.
6. **Há um teto de execuções de tarefas de pé** (`AV_TASK_SERVICES_MAX`, padrão 8), separado dos serviços do
   projeto.

## Alternativas descartadas

- **Cadastrar um serviço por tarefa.** Dobra o cadastro e deixa o agent, por tabela, criando serviços; o
  comando continua sendo só o que o usuário salvou.
- **Trocar a porta dentro do comando.** Exigiria interpolar texto no shell, que é justamente o que `shell.rs`
  proíbe, e cada shell teria a própria sintaxe.
- **Um campo `porta` no serviço em vez de marcas.** Não resolve a pasta de dados nem a porta de outro serviço
  (a UI que precisa do endereço da API).
- **Parar o serviço do projeto e subir o da tarefa no lugar.** Derruba o que o usuário está usando e só cabe uma
  tarefa por vez.

## Consequências

- Um serviço sem nenhuma marca continua funcionando na pasta do projeto, mas **não sobe para uma tarefa**: ele
  usaria a porta e os dados da execução do projeto (o daemon da worktree abrindo o banco de verdade). O start
  recusa com o motivo; para rodar nos dois lugares, o cadastro precisa das marcas.
- A worktree parte do `HEAD` sem `node_modules` nem `target`. A preparação do serviço instala as dependências
  (e roda uma vez por tarefa com `every_start` desligado); o primeiro build de Rust de cada worktree é do zero,
  a menos que o usuário aponte um `CARGO_TARGET_DIR` comum no ambiente do serviço.
- O app mostra a versão da tarefa no painel de detalhes, com o endereço para abrir. O log dela tem WebSocket
  próprio (`/api/tasks/{id}/services/{service}/ws`), ainda sem tela: quem o lê hoje é o agent.
- As transições de serviço que os plugins e bots escutam continuam sendo só as da execução do projeto.
