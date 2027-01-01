---
id: primeira-tarefa
title: Primeira tarefa
title_en: First task
category: start
order: 20
icon: Rocket
keywords: [começar, início, quickstart]
---

# Primeira tarefa

Faça uma pergunta sobre um projeto sem alterar os arquivos. Escolha [pelo app](#pelo-app)
ou [pela CLI](#pela-cli). Você precisa da [instalação](instalacao.md), de uma pasta de projeto
e de pelo menos uma CLI de agent com login. Os comandos abaixo usam Claude Code como exemplo.

**O que esperar:** uma explicação do projeto que cite arquivos reais, sem nenhum arquivo alterado. Em **Somente leitura**, o agent lê,
mas não edita nem roda comandos. O pedido usa o plano ou os créditos da sua conta na CLI.

## Pelo app

1. Abra o app (`pnpm tauri dev` em `app/`, ou o instalador do [Release](instalacao.md#binários-prontos-github-release)).
   Na primeira abertura, ele mostra o **assistente de configuração** num modal no centro da tela, com seis passos que
   podem ser pulados: **Idioma, tema e avisos**, **CLIs** (as CLIs encontradas, a versão e o login de cada
   uma), **Projeto**, **Como você delega** (agent, autonomia e worktree padrão, e os presets prontos),
   **Ligações** (opcional) e **Primeira tarefa**. Com o daemon fora do ar, ele abre assim mesmo e diz o que
   fazer. Os detalhes estão em [App desktop](../guias/app/README.md#primeiros-passos).
2. **Adicione um projeto.** No passo **Projeto**, digite o **Diretório do projeto** (aceita `~`) ou use
   **Escolher pasta…** e salve, ou clique em **Cadastrar** numa das pastas onde as CLIs já têm sessões. Fora
   do assistente, o mesmo cadastro fica em **Adicionar**, na barra lateral. O app só lê tarefas e sessões
   locais das pastas que você adiciona.
3. **Delegue.** No passo **Primeira tarefa**, um pedido pronto (como **Explicar a arquitetura**) abre o
   **Delegar tarefa** já preenchido com o projeto, a CLI padrão (ou o preset escolhido em **Quem faz**) e
   autonomia **Somente leitura**; revise e
   clique em **Delegar**. **Escrever o meu** abre o diálogo com o pedido em branco. Depois, o Delegar abre
   pela tecla `n`, pelo botão **Novo trabalho** ou pela paleta (`Ctrl+K`). Sem projeto cadastrado, o diálogo
   pede para adicionar um antes.
4. **Acompanhe.** A tarefa abre como um chat: as mensagens, ferramentas e o resultado aparecem ao vivo,
   e a caixa de mensagem continua a conversa depois que o turno termina.
5. **Confira.** Quando o estado for **Concluída**, abra um dos arquivos citados e veja se a explicação combina com ele.
   Se a tarefa falhar, a tela mostra a causa e [o que fazer](../guias/app/tarefa.md#falhas).

As telas do app estão nos [guias do app](../guias/app/README.md); o diálogo de envio, em [Delegar tarefa](../guias/app/delegar.md). A tarefa criada pelo app aparece também em
`av ps -a`, e a criada pela CLI aparece no app: os dois falam com o mesmo daemon.

## Pela CLI

### 1. Suba o daemon

```sh
av daemon
```

Ele fica em primeiro plano em `127.0.0.1:7317` e para com `Ctrl+C`. Deixe esse terminal aberto
e use outro para os próximos passos. Este passo é opcional, pois `av run` sobe
o daemon em segundo plano se ele não estiver respondendo (veja [Daemon e app](daemon-e-app.md)).

### 2. Confira as CLIs

```sh
av agents                # CLIs suportadas e se estão instaladas
av models claude         # modelos aceitos em --model e níveis de --effort
```

### 3. Delegue

```sh
cd ~/projeto
av run claude "explique a arquitetura deste repo" -a read-only -f
```

- O primeiro argumento é o agent (`claude`, `codex`, `omp`, `agy`) ou o nome de um preset (`av presets`).
- `-C <pasta>` escolhe a pasta de trabalho; sem ela, vale a pasta atual.
- `-a read-only` deixa o agent só ler, sem rodar comandos. O padrão é `full`, que edita e roda comandos (ou a autonomia do preset). Os níveis estão em
  [Autonomia](../referencia/autonomia.md).
- `-f` acompanha a saída até a tarefa terminar. O `av` sai com 0 se a tarefa foi concluída e com 1 se
  falhou ou foi cancelada.

Num repositório Git, rode `git status --short` antes e depois: a saída deve ser a mesma, se ninguém mais estiver mexendo na pasta.
Se a tarefa não começar ou falhar, rode `av doctor`, que mostra o que não está bem e o que resolve.

Sem `-f`, o `av run` imprime o id da tarefa e volta na hora. A tarefa continua no daemon.

### 4. Acompanhe

Substitua `1f81` pelo
prefixo do ID da sua tarefa. Prefira o ID completo se houver mais de uma com o mesmo prefixo.

```sh
av ps -a                 # inclui as tarefas finalizadas
av logs 1f81 -f          # eventos da tarefa, ao vivo (o id aceita prefixo)
av watch                 # tabela ao vivo de todas as tarefas ativas (Ctrl+C sai)
av show 1f81             # detalhes: status, custo, resultado
```

### 5. Continue a conversa

```sh
av send 1f81 "quais arquivos devo ler primeiro e por quê?" -f
```

`av send` retoma a sessão na mesma tarefa. Confira se a resposta indica os arquivos e relaciona
cada um à arquitetura que o agent acabou de descrever.

### 6. Trabalhe isolado e revise o diff

Este exercício opcional permite editar arquivos. Use um repositório Git de teste e crie uma
nova tarefa isolada. Por exemplo, peça uma melhoria pequena no README.

```sh
av run claude -w "Adicione ao README um exemplo de uso baseado nos comandos existentes" -f
```

A tarefa termina como **para revisar**, e o README da sua pasta ainda não mudou. Copie o ID da **nova** tarefa. Substitua `ID` por ele em `av diff ID` e leia as alterações.
Escolha apenas um dos caminhos a seguir.

- **Manter** — confira a branch atual e use `av merge ID` para integrar as alterações e remover a worktree.
- **Descartar** — use `av discard ID` apenas se quiser perder as alterações isoladas.

Mais detalhes em [Worktrees](../conceitos/worktrees.md) e no [guia da CLI](../guias/cli.md).

## Do primeiro pedido à revisão

1. **Explore.** Abra o [Chat](../guias/app/chat.md#onde-começa) e pergunte “Onde o projeto explica a instalação?”.
   Confira os caminhos sugeridos antes de escolher o arquivo a melhorar.
2. **Isole a alteração.** Abra **Novo trabalho → [Delegar tarefa](../guias/app/delegar.md)** e escolha um projeto Git.
   Em **Opções**, selecione **Total** para permitir edições e comandos e marque **Isolar numa worktree**.
   Peça “Documente um comando de instalação que já existe no projeto. Altere apenas o README”.
3. **Acompanhe.** Abra [Quadro → Execuções](../guias/app/quadro.md#execuções) e localize a tarefa.
   Se houver uma pergunta, responda na conversa para o agent continuar.
4. **Confira a entrega.** Abra [Revisar mudanças](../guias/app/tarefa.md#revisar-mudanças).
   Verifique se só o README mudou e se o comando existe. Se faltar um requisito, peça o ajuste
   na mesma conversa antes de decidir sobre a integração.
5. **Conclua a revisão.** Escolha [Mesclar ou Descartar](../conceitos/worktrees.md#revisar-mesclar-e-descartar).
   **Mesclar** integra a alteração na branch de destino. **Descartar** remove a worktree e suas alterações.
