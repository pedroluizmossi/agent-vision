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

## Conexão

O plugin **Code Index** já vem ligado com o app, no Linux e no Windows. O servidor e a CLI são instalados à parte. Em
**Configurações → Plugins**, abra **Configurações** no cartão dele e escolha a **Conexão**:

- **Servidor MCP** usa as ferramentas do servidor e o login existente. A visão do projeto precisa dele.
- **CLI** usa `code-index` do PATH ou `CODE_INDEX_BIN`, com a configuração dela. Oferece busca, símbolo, grep e grafo (chamadores,
  chamados e implementações), com filtro opcional `repo`. Não há visão do projeto.
- **Automático** tenta o servidor antes da CLI. A escolha é feita antes da chamada: uma consulta que falhou não é reenviada.

**Testar conexão** confere o que está na tela, antes de salvar.

## Login

O login é o mesmo do `code-index login`:

- O daemon lê `CODE_INDEX_URL`/`CODE_INDEX_TOKEN` ou o arquivo
  `$XDG_CONFIG_HOME/code-index/credentials.toml` (sem `XDG_CONFIG_HOME`,
  `~/.config/code-index/credentials.toml`). `CODE_INDEX_CREDENTIALS` muda o caminho.
- Vale a regra da CLI do code-index: o token do arquivo só vale para o servidor gravado com ele.
- O daemon não guarda token. **Servidor**, no cartão do plugin, é opcional: vazio usa o do ambiente ou do `code-index login`. O teste
  mostra o dono do token e avisa se ele não pode ler ou se o endereço usa `http://` fora desta máquina.
- O token só vai no header `Authorization` das chamadas do daemon e nunca chega ao app nem às CLIs. O
  acesso é só de leitura (`search:read`).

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

Sem o code-index configurado, a seção da visão do projeto não aparece. Outro plugin com a capacidade
[`code_insights`](../../referencia/provedores.md#código) pode atendê-la.

## Ferramentas nas tarefas

Marque **Code Index** em **Ferramentas de plugins**, no [preset](../presets-e-modelos.md#como-funciona). As tarefas dele recebem,
pelo MCP do daemon (`/mcp/{tarefa}`), as ferramentas do code-index (`search_code`, `find_symbol`, `find_callers`, `impact`,
`read_file_lines`...) com o prefixo `code-index__`, por exemplo `code-index__search_code`. O daemon põe o token em cada chamada.
Um passo [Ferramenta de plugin](../app/workflows.md#usar-um-plugin-num-passo) de um workflow usa as mesmas.

- Vale para as quatro CLIs. O Oh My Pi recebe por `av_tools` e `av_call`
  ([Conexões e skills](../conexoes.md#oh-my-pi)).
- Uma tarefa que só lê recebe as ferramentas de leitura, mas nunca as de delegação, nem chamando pelo
  nome. No Claude Code, ela roda num modo próprio (ver [Autonomia](../../referencia/autonomia.md#exceção-claude-code-só-leitura-com-ferramentas-do-daemon)).

## Janela de ajuda

A janela de ferramentas **Ajuda** (botão **Perguntar ao assistente** na faixa da direita, `Alt+3` ou a
paleta) abre um chat com o preset **Assistente de ajuda**: Claude Code (`sonnet`), só leitura, sem
delegação. Ele responde perguntas sobre o código e a documentação
citando `repo/caminho:linha`.

- O preset vem pronto num banco novo e, num banco existente, é criado na primeira pergunta. Dá para
  editá-lo como qualquer preset (o botão procura pelo nome).
- O projeto é opcional. **Sem projeto (só o índice de código)** roda a conversa numa pasta vazia do assistente
  (`help`, ao lado do banco); escolher um projeto deixa ele ler também os arquivos desse projeto. Sem
  escolha salva, o painel sugere o projeto da tela atual.
- Sem um índice de código configurado, o assistente só responde com um projeto escolhido, lendo os arquivos dele.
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
