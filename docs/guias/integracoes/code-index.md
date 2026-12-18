---
id: code-index
title: Assistente de ajuda
title_en: Help assistant
category: start
order: 30
icon: MessageCircleQuestionIcon
panels: ["help"]
---

# code-index

Integração com o code-index (projeto `database-index`), um índice de código e documentação que roda num
servidor próprio. Com ele configurado, o agent-vision mostra na visão de cada projeto o que o índice sabe
do repositório e dá às tarefas as ferramentas de busca dele.

## Instalação e transporte

No Linux, instale e habilite o [plugin oficial](../plugins.md#ferramentas-externas) e marque **Code Index** no preset. O AV não instala o servidor ou a CLI. No Windows a integração permanece nativa.

- **Servidor MCP** usa o catálogo do servidor e o login existente. O painel do projeto e as ações de delegação usam a API HTTP.
- **CLI** usa `code-index` do PATH ou `CODE_INDEX_BIN`. O plugin oferece busca, símbolo, grep e grafo (chamadores, chamados e implementações), com filtro opcional `repo`. Não há painel HTTP do projeto nesse modo. A CLI usa sua própria configuração. **Verificar transporte** confere se o executável responde a `--help`.
- **Automático** tenta o catálogo MCP antes da CLI. O transporte é escolhido antes da chamada. Uma consulta que falhou não é reenviada.

## Login

O login é o mesmo do `code-index login`:

- O daemon lê `CODE_INDEX_URL`/`CODE_INDEX_TOKEN` ou o arquivo
  `$XDG_CONFIG_HOME/code-index/credentials.toml` (sem `XDG_CONFIG_HOME`,
  `~/.config/code-index/credentials.toml`). `CODE_INDEX_CREDENTIALS` muda o caminho.
- Vale a regra da CLI do code-index: o token do arquivo só vale para o servidor gravado com ele.
- O daemon não guarda token. No cartão do plugin em **Configurações → Plugins** (no Windows, **Configurações → Code Index**) ficam só o liga/desliga e uma
  URL opcional (vazia usa a do ambiente ou do `code-index login`), com **Testar conexão** (mostra o dono
  do token e os scopes).
- O token só vai no header `Authorization` das chamadas do daemon e nunca chega ao app nem às CLIs. O
  acesso é só de leitura (`search:read`).

A configuração fica na tabela `settings` (chave `code_index`).

## Visão do projeto

O projeto é ligado ao repo do índice pelo remote do git (comparado com a URL do git de cada repo do
índice; sem uma URL reconhecível, pelo nome `dono__repo` ou `repo`). A seção mostra:

- o resumo do repo (cartão), dono no DDD, camada e linguagem;
- o commit indexado comparado ao seu HEAD (calculado a cada pedido, sem rede);
- **Por onde começar**: os arquivos mais chamados. Clicar abre o Delegar com a referência;
- documentação ligada;
- **Quem usa**: repos dependentes, com a versão que usam. Os que também são projetos seus viram link;
- **Bibliotecas internas desatualizadas**;
- vulnerabilidades do Dependency-Track.

Cada bloco tem uma ação:

| Ação                      | Bloco                                  | O que faz                                                                                          |
| ------------------------- | -------------------------------------- | -------------------------------------------------------------------------------------------------- |
| **Delegar correção**      | vulnerabilidades                       | abre o Delegar no projeto com o pedido de correção já escrito                                      |
| **Delegar atualização**   | libs internas atrás da última versão   | abre o Delegar no projeto com o pedido de atualização já escrito                                   |
| **Delegar nos dependentes** | Quem usa                             | uma tarefa por projeto local que usa este repo, numa worktree própria, com as libs dele no prompt  |

O daemon guarda a consulta por 5 minutos; **Atualizar** pede de novo (`?refresh=true`). O conteúdo do
índice (resumos escritos por LLM, títulos da wiki) não é confiável: o daemon repassa só campos
conhecidos, com tamanho limitado e links só `http(s)`, e o app mostra tudo como texto.

Sem o code-index configurado, a seção da visão do projeto não aparece.

## Ferramentas nas tarefas

Um preset com o plugin habilitado (no Windows, **Consulta o code-index**) (ver [Presets](../presets-e-modelos.md#como-funciona)) faz as
tarefas dele receberem, pelo MCP do daemon (`/mcp/{tarefa}`), as ferramentas do MCP do code-index
(`search_code`, `find_symbol`, `find_callers`, `impact`, `read_file_lines`...). O daemon repassa cada
chamada HTTP com o token. O plugin prefixa os nomes com `code-index__`, por exemplo `code-index__search_code`.

- Vale para Claude Code e Codex. O Oh My Pi recebe por `av_tools` e `av_call`, menos na tarefa só leitura,
  que roda sem extensões ([Conexões e skills](../conexoes.md#oh-my-pi)).
- Uma tarefa que só lê recebe as ferramentas de leitura, mas nunca as de delegação, nem chamando pelo
  nome. No Claude Code, ela roda num modo próprio (ver [Autonomia](../../referencia/autonomia.md#exceção-claude-code-só-leitura-com-ferramentas-do-daemon)).

## Janela de ajuda

A janela de ferramentas **Ajuda** (botão **Perguntar ao assistente** na faixa da direita, `Alt+3` ou a
paleta) abre um chat com o preset **Assistente code-index**: Claude Code (`sonnet`), só leitura, sem
delegação e sem teto de custo próprio. Ele responde perguntas sobre o código e a documentação
citando `repo/caminho:linha`.

- O preset vem pronto num banco novo e, num banco existente, é criado na primeira pergunta. Dá para
  editá-lo como qualquer preset (o botão procura pelo nome).
- O projeto é opcional. **Sem projeto (só o code-index)** roda a conversa numa pasta vazia do assistente
  (`help`, ao lado do banco); escolher um projeto deixa ele ler também os arquivos desse projeto. Sem
  escolha salva, o painel sugere o projeto da tela atual.
- Sem o code-index configurado, o assistente só responde com um projeto escolhido, lendo os arquivos dele.
- A conversa é uma tarefa `chat` como as do painel inferior e continua aberta ao reabrir a janela. Desde a
  primeira pergunta dá para anexar arquivos, citar arquivos do projeto escolhido com **@**, trocar o
  modelo e o esforço do preset (botão ao lado de **Perguntar**) e usar **↑** para trazer pedidos
  anteriores; depois, o campo é o mesmo da [conversa da tarefa](../app/tarefa.md#campo-da-conversa).
- A janela começa flutuando no canto inferior direito. Ali ela redimensiona pela alça do canto superior
  esquerdo (setas também; duplo clique volta ao tamanho padrão) e guarda o tamanho. **Encaixar**, no
  menu ⋮, a põe na posição dela como as outras janelas.
- **Configurações → Geral → Janela de ajuda** esconde a janela.

A conversa aberta, o projeto escolhido e o tamanho flutuante ficam em `av.help.chat`, `av.help.project` e
`av.layout.help`.
