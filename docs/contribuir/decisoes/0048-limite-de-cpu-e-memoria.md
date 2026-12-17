# 0048. Limite opcional de CPU e memória para o que o daemon abre

- **Estado:** aceita
- **Data:** 2026-12-17

## Contexto

Um build ou um agent pesado disputa CPU e memória com o app e com o resto do computador, e tudo engasga junto. O
daemon é o dono desses processos e não tinha como conter a soma deles.

## Decisão

Uma opção em **Configurações → Sistema**, desligada por padrão, só no Linux com systemd e cgroup v2. Ligada, o daemon
cria uma unidade temporária no systemd do usuário, e tarefas, serviços e terminais entram no cgroup dela logo depois
de abrir. O teto vale para a soma, em porcentagem do computador: `CPUQuota`, `MemoryHigh` e `MemoryMax`, mais um
`CPUWeight` baixo, que cede a vez quando a CPU está disputada.

Só o token mestre muda a opção, para um agent não subir o próprio teto.

## Consequências

- No teto de memória, o kernel encerra um processo do grupo, e a tarefa ou o serviço dele pode falhar. O app fica de pé.
- Se o grupo não puder ser criado, ou um processo não puder entrar nele, o processo roda sem limite, com aviso no log.
- O que já rodava ao ligar só entra ao ser aberto de novo.
- O disco fica de fora: o systemd do usuário não recebe o controlador `io` por padrão.

## Alternativas descartadas

- **`nice` e `ionice`:** cedem a vez na CPU, mas não seguram a memória, que é o que trava o computador.
- **Um teto por processo** (`systemd-run` na frente de cada comando): dez tarefas dentro do limite ainda somam demais, e
  o comando da CLI mudaria.
- **`setrlimit`:** conta a memória reservada de cada processo, não a usada pelo grupo, e derruba o Node.
