# agent-vision

[![Site](https://img.shields.io/badge/site-agent--vision-ff9f45)](https://pedroluizmossi.github.io/agent-vision/)
[![Versão](https://img.shields.io/github/v/release/pedroluizmossi/agent-vision?label=vers%C3%A3o)](https://github.com/pedroluizmossi/agent-vision/releases/latest)
[![CI](https://github.com/pedroluizmossi/agent-vision/actions/workflows/ci.yml/badge.svg?branch=master)](https://github.com/pedroluizmossi/agent-vision/actions/workflows/ci.yml)
[![Linux e Windows](https://img.shields.io/badge/sistemas-Linux%20%7C%20Windows-58b6ff)](docs/comecar/instalacao.md)
[![Licença MIT](https://img.shields.io/github/license/pedroluizmossi/agent-vision?label=licen%C3%A7a)](LICENSE)

**Conheça o projeto no site: [pedroluizmossi.github.io/agent-vision](https://pedroluizmossi.github.io/agent-vision/)**. Lá também estão a
[documentação](https://pedroluizmossi.github.io/agent-vision/docs/) e as [novidades de cada versão](https://pedroluizmossi.github.io/agent-vision/novidades.html).

Se você já usa o **Claude Code**, o **Codex**, o **Oh My Pi** ou o **Antigravity** no terminal, o agent-vision é
o painel que faltava: você manda o trabalho para eles por um lugar só e vê, ao vivo, o que cada um está
fazendo, o que mudou no seu código e quanto custou.

Ele roda inteiro na sua máquina e usa as CLIs que você já tem instaladas, com o login que elas já têm. Não
há conta nova para criar nem servidor para onde o seu código vai.

![Pedir uma tarefa pela tela inicial e acompanhar o agent trabalhando](docs/imagens/readme/delegar.gif)

## O que dá para fazer

**Tocar várias tarefas ao mesmo tempo.** Você pede uma coisa ao Claude Code, outra ao Codex, e continua
trabalhando. Cada pedido vira uma tarefa com a conversa inteira guardada: o que o agent leu, os comandos que
rodou, os arquivos que editou e a resposta final. Dá para voltar a qualquer uma e continuar a conversa de
onde parou.

**Revisar antes de aceitar.** Uma tarefa pode rodar numa cópia separada do projeto (uma *worktree* do git, com
branch própria). O agent edita à vontade ali, e a sua pasta fica intacta. No fim você vê o diff e decide:
mescla, pede um ajuste ou descarta tudo.

**Escolher até onde o agent pode ir.** Cada tarefa tem um nível de autonomia:

| Nível | O que o agent pode fazer |
| --- | --- |
| Total (padrão) | Lê, edita arquivos e roda comandos, sem perguntar. |
| Somente leitura | Lê o projeto e responde. Não altera nada nem roda comandos. |

O que cada nível vira em cada CLI está em [Autonomia](docs/referencia/autonomia.md).

**Saber quanto custou.** Cada tarefa mostra o custo e os tokens gastos. A tela **Uso** soma por dia, por
projeto, por agent e por modelo, e exporta em CSV.

**Deixar um agent chamar outro.** Uma tarefa pode dividir o trabalho e passar partes para outros agents, por
exemplo um que implementa e outro que revisa. Você vê a árvore inteira e o resultado de cada parte. Há limite
de quantas subtarefas e de quantos níveis, para nada sair do controle
([Orquestração](docs/guias/orquestracao.md)).

**Automatizar o que se repete.** Um *bot* é um agent que você cadastra uma vez, com uma missão: revisar todo
pull request que abre, ou escrever um relatório toda segunda às 9h. Ele roda quando algo acontece no projeto
ou numa hora marcada ([Bots](docs/guias/app/bots.md), [Agendamentos](docs/guias/app/agendamentos.md)).

**Trazer o trabalho de onde ele já está.** Issues do GitHub e work items do Azure DevOps aparecem no quadro e
viram tarefas. O agent-vision usa o login das CLIs `gh` e `az` que você já tem
([GitHub](docs/guias/integracoes/github.md), [Azure DevOps](docs/guias/integracoes/azure-devops.md)).

## Como é o app

### Visão geral

A tela inicial. No alto, um campo para perguntar algo sobre o projeto, pedir uma tarefa ou montar um plano com
vários agents. Embaixo, o que está rodando agora, o que espera uma decisão sua (em **Sua atenção**), o que
terminou há pouco e quanto você gastou hoje.

![Tela inicial com três tarefas esperando revisão e o custo do dia](docs/imagens/readme/visao-geral.png)

### A conversa da tarefa

Tudo o que o agent fez, na ordem: o que ele disse, cada arquivo lido, cada edição com as linhas que entraram
e saíram, cada comando com a saída. O resultado fica destacado no fim, com o tempo e o custo. A caixa de
mensagem embaixo continua a conversa.

![Conversa de uma tarefa: o teste que o agent escreveu e o resumo do que ele fez](docs/imagens/readme/tarefa.png)

### Revisar as mudanças

Para a tarefa que rodou isolada, **Revisar mudanças** abre o diff de tudo o que o agent alterou. Nada disso
chegou à sua pasta ainda. **Mesclar** traz as mudanças para a sua branch, **Descartar** joga fora, e dá para
baixar o `.patch`.

![Diff de dois arquivos, com os botões Descartar e Mesclar em main](docs/imagens/readme/revisao.png)

### Quadro

Todas as tarefas de todos os projetos, agrupadas por situação: rodando, esperando revisão, concluídas, com
falha. Cada linha mostra o agent, o resumo do resultado, há quanto tempo foi e o custo. As outras abas mostram
o plano do projeto (épicos, features e tarefas) e o trabalho em andamento.

![Quadro com uma tarefa para revisar e três concluídas](docs/imagens/readme/quadro.png)

As imagens são de uma instalação de demonstração, com projetos e respostas de exemplo.

## Instalar

Funciona no **Linux** e no **Windows**. Não há versão para macOS.

Você precisa de pelo menos uma das CLIs instalada e com login feito: `claude`, `codex`, `omp` ou `agy`.

**Jeito mais fácil: baixar pronto.** A [página de releases](https://github.com/pedroluizmossi/agent-vision/releases/latest)
tem o app para Linux (`.deb`, `.rpm` e AppImage) e para Windows (baixe o `-setup.exe`; o `.msi` é para distribuir em várias máquinas), e a CLI `av` em separado, para usar no terminal.
O app já traz tudo o que precisa para funcionar e avisa quando sai uma versão nova.

**Pelo código-fonte.** Com Rust e Node + pnpm instalados:

```sh
git clone https://github.com/pedroluizmossi/agent-vision
cd agent-vision
cargo install --path crates/cli        # instala o comando `av`
cd app && pnpm install && pnpm tauri dev   # abre o app
```

No Linux o app precisa do `gtk4`. A lista completa de requisitos, por sistema, está em
[Instalação](docs/comecar/instalacao.md), e o que muda no Windows em [Windows](docs/comecar/windows.md).

## Primeira tarefa

### Pelo app

Na primeira vez, o app abre um assistente de configuração. Ele mostra quais CLIs encontrou e se cada uma está
logada, pede a pasta de um projeto e pergunta como você prefere trabalhar. Depois disso, escreva o pedido no
campo da tela inicial e envie. A tarefa abre na hora e você acompanha o agent trabalhando.

### Pelo terminal

```sh
cd ~/meu-projeto

# Uma pergunta, sem deixar o agent alterar nada, acompanhando a resposta:
av run claude "explique a arquitetura deste repo" -a read-only -f

# Uma mudança numa cópia separada do projeto:
av run claude -w "refatore o módulo de pagamentos" -f

av ps                  # o que está rodando
av diff 1f81           # o que a tarefa 1f81 mudou
av merge 1f81          # aceita as mudanças
av discard 1f81        # ou joga fora
av send 1f81 "agora rode os testes"    # continua a conversa
```

O id da tarefa pode ser abreviado: bastam os primeiros caracteres. O passo a passo completo está em
[Primeira tarefa](docs/comecar/primeira-tarefa.md), e todos os comandos em [CLI](docs/referencia/cli.md).

## Como funciona

O agent-vision tem três partes:

- O **daemon**, um programa que fica rodando em segundo plano. É ele quem abre as CLIs dos agents, lê o que
  elas respondem e guarda tudo num banco SQLite na sua máquina.
- O **app** e o comando **`av`**, que são duas formas de conversar com o daemon. Um não depende do outro.

```
 app ──┐                          ┌──► claude
       ├──► daemon (127.0.0.1) ───┼──► codex
 av  ──┘        │                 ├──► omp
                └─ SQLite         └──► agy
```

Por isso fechar o app ou o terminal não interrompe uma tarefa: ela continua no daemon, e você a reencontra
quando voltar. A exceção é quando o próprio app subiu o daemon, que então fecha junto com ele
([Daemon e app](docs/comecar/daemon-e-app.md)).

O daemon só aceita conexões da própria máquina e exige um token, gravado num arquivo que só o seu usuário lê.
O que ele guarda e o que ele protege está em [Armazenamento](docs/conceitos/armazenamento.md) e
[Segurança](docs/conceitos/seguranca.md).

## Documentação

Tudo fica em [`docs/`](docs/README.md). O [site](https://pedroluizmossi.github.io/agent-vision/docs/) publica as mesmas
páginas, com busca, e o app as abre pelo ícone de livro. Por onde
começar, conforme o que você quer:

| Quero... | Leia |
| --- | --- |
| Instalar e rodar a primeira tarefa | [Instalação](docs/comecar/instalacao.md), [Primeira tarefa](docs/comecar/primeira-tarefa.md) |
| Conhecer as telas do app | [App desktop](docs/guias/app/README.md) |
| Usar só o terminal | [Guia da CLI](docs/guias/cli.md), [referência da CLI](docs/referencia/cli.md) |
| Guardar um agent já configurado para reusar | [Presets](docs/guias/presets-e-modelos.md) |
| Fazer agents trabalharem juntos | [Orquestração](docs/guias/orquestracao.md) |
| Subir os servidores do projeto pelo app | [Serviços](docs/guias/servicos.md) |
| Entender custos e limites | [Custos e limites](docs/conceitos/custos-e-limites.md) |
| Entender as cópias isoladas | [Worktrees](docs/conceitos/worktrees.md) |
| Integrar com outra ferramenta | [API REST](docs/referencia/api-rest.md), [WebSocket](docs/referencia/websocket.md), [MCP](docs/referencia/mcp.md), [Webhook](docs/guias/integracoes/webhook.md) |
| Ajustar o comportamento do daemon | [Variáveis de ambiente](docs/referencia/ambiente.md) |

## Contribuir

Comece pelo [guia de desenvolvimento](docs/contribuir/desenvolvimento.md), que explica como montar o ambiente
e rodar os testes. O [`AGENTS.md`](AGENTS.md) tem o mapa do código e as regras do projeto, e as
[decisões de arquitetura](docs/contribuir/decisoes/README.md) contam por que as coisas são como são.

```sh
cargo test && cargo clippy --all-targets
cd app && pnpm test && pnpm typecheck
```

## Licença

[MIT](LICENSE). Para relatar uma vulnerabilidade, veja [SECURITY.md](SECURITY.md).
