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

Do zero até uma tarefa concluída, pela CLI `av` e pelo app. Supõe a [instalação](instalacao.md) feita e
pelo menos uma CLI de agent (`claude`, `codex` ou `omp`) com login.

## Pela CLI

### 1. Suba o daemon

```sh
av daemon
```

Ele fica em primeiro plano em `127.0.0.1:7317` e para com `Ctrl+C`. O passo é opcional: `av run` sobe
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

- O primeiro argumento é o agent (`claude`, `codex`, `omp`) ou o nome de um preset (`av presets`).
- `-C <pasta>` escolhe a pasta de trabalho; sem ela, vale a pasta atual.
- `-a read-only` deixa o agent só ler, sem rodar comandos. O padrão é `full`, que edita e roda comandos (ou a autonomia do preset). Os níveis estão em
  [Autonomia](../referencia/autonomia.md).
- `-f` acompanha a saída até a tarefa terminar. O `av` sai com 0 se a tarefa foi concluída e com 1 se
  falhou ou foi cancelada.

Sem `-f`, o `av run` imprime o id da tarefa e volta na hora. A tarefa continua no daemon.

### 4. Acompanhe

```sh
av ps                    # tarefas ativas
av logs 1f81 -f          # eventos da tarefa, ao vivo (o id aceita prefixo)
av watch                 # tabela ao vivo de todas as tarefas ativas (Ctrl+C sai)
av show 1f81             # detalhes: status, custo, resultado
```

### 5. Continue a conversa

```sh
av send 1f81 "agora rode os testes" -f
```

`av send` retoma a sessão do agent na mesma tarefa.

### 6. Trabalhe isolado e revise o diff

Para o agent editar sem tocar na sua cópia do projeto, rode numa worktree (a pasta precisa ser um
repositório git):

```sh
av run claude -w "refatore o módulo X" -f   # worktree e branch av/<id>
av diff 1f81                                # diff contra o commit de partida
av merge 1f81                               # mescla na branch atual e remove a worktree
av discard 1f81                             # ou joga tudo fora
```

Mais detalhes em [Worktrees](../conceitos/worktrees.md) e no [guia da CLI](../guias/cli.md).

## Pelo app

1. Abra o app (`pnpm tauri dev` em `app/`, ou o instalador do [Release](instalacao.md#binários-prontos-github-release)).
   Na primeira abertura, ele mostra o **assistente de configuração** num modal no centro da tela, com seis passos que
   podem ser pulados: **Idioma, tema e avisos**, **Agents** (as CLIs encontradas, a versão e o login de cada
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

As telas do app estão nos [guias do app](../guias/app/README.md); o diálogo de envio, em [Delegar tarefa](../guias/app/delegar.md). A tarefa criada pelo app aparece também em
`av ps`, e a criada pela CLI aparece no app: os dois falam com o mesmo daemon.
