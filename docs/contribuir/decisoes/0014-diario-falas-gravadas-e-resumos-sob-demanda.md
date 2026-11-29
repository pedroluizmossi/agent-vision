# 0014. Diário: falas gravadas e resumos sob demanda

- **Estado:** aceita e implementada (branch `diario`: `crates/core/src/journal.rs`, `crates/daemon/src/journal.rs`;
  uso em [Diário](../../guias/app/diario.md))
- **Data:** 2026-11-28 (branch `conexoes`, antes da implementação); revista no mesmo dia, antes da
  implementação, com o suporte do narrador ao OpenCode Go

## Contexto

O narrador do mural ao vivo escreve uma frase por lote de eventos de tarefas, chats e sessões locais.
Essas falas eram descartáveis: só existem com o mural aberto e ficam na memória da janela do app, que
perde tudo ao recarregar. E não serviam para nada depois.

O modelo do narrador fica numa API compatível com OpenAI (`/chat/completions` com saída JSON por esquema),
de dois tipos ([Ao vivo](../../guias/app/ao-vivo.md#provedor-do-modelo)):

- **Local**: por padrão o Spark (`spark-x2.6-4b`), um modelo pequeno no llama-swap, em `http://` só em
  loopback.
- **Externa**: só `https://`, com o **OpenCode Go** (`https://opencode.ai/inference/go/openai/v1`, modelo
  `beam-free`) como provedor pronto. Aí os eventos do lote saem da máquina e cada chamada conta no limite
  do provedor. Cada conversa manda um `x-opencode-session` próprio, que o OpenCode Go exige.

A chave da API tem três formas: referência (variável do daemon ou comando, como nas conexões) ou a
**chave salva** pelo app, num arquivo 0600 em `secrets/` ao lado do banco, presa ao host em que foi
salva e nunca devolvida pela API. Esta é a exceção à regra de só guardar referência
([segurança](../../conceitos/seguranca.md)). **Listar modelos** lê `<endereço>/models` e marca os que a API
diz aceitar saída JSON (`capabilities.structured_output`, que o OpenCode informa).

O que falta é outra coisa: entender depois o que aconteceu numa tarefa ou sessão, e num projeto num
período, sem reler o log inteiro. As forças em jogo:

- **Fidelidade.** Uma fala é uma frase por lote de até 32 eventos, escrita pelo modelo do narrador (o Spark
  local tem 4B) a partir de um lote só, e que às vezes fica calado; resumir as falas acumula os erros dele
  e só cobre o tempo em que o mural esteve aberto, qualquer que seja o provedor.
- **Tamanho.** O log bruto de uma sessão longa passa de centenas de milhares de tokens, quase tudo saída
  de ferramenta que não muda o entendimento.
- **Custo e privacidade.** Um bom resumo pede um modelo maior, às vezes de um provider externo: o
  conteúdo sai da máquina e cada chamada custa. Rodar isso sozinho, o tempo todo, gasta sem ninguém pedir.
- O core não tem rede ([0005](0005-core-sem-rede.md)) e as pastas das CLIs são só lidas
  ([0008](0008-sessoes-locais-somente-leitura.md)).

## Decisão

**O daemon mantém um diário por tarefa e sessão: as falas do narrador são gravadas, e o resumo (de uma
tarefa ou sessão) e o panorama (de um projeto num período) são gerados só quando o usuário pede, por um
modelo de resumo separado do narrador, a partir de uma evidência compacta extraída do log por código.**

### Camadas

| Camada | Quando nasce | Fonte | Modelo |
| --- | --- | --- | --- |
| **Fala** | um lote de eventos com o mural aberto (como hoje) | os eventos do lote | o do narrador (Spark local ou OpenCode Go) |
| **Resumo** | o usuário pede, na tela da tarefa ou da sessão | a evidência compacta | o de resumo |
| **Panorama** | o usuário pede, por projeto e período | os resumos do período | o de resumo |

Nada roda em segundo plano além do narrador, que continua só com o mural aberto.

### Evidência compacta

O resumo não lê as falas nem o log bruto: lê uma **evidência compacta**, montada por código (sem modelo)
a partir dos eventos da tarefa ou do histórico da sessão:

- inteiros: os pedidos do usuário e as respostas finais do agent em cada turno;
- uma linha por chamada de ferramenta (nome e argumentos encurtados) e os erros completos;
- os arquivos criados ou editados (das chamadas e, na worktree, do diff);
- testes e builds: o comando e o resultado;
- o resultado final, o custo, a duração e as subtarefas com o estado de cada uma;
- as falas, se houver, só como pistas de linha do tempo, nunca como fonte.

Cada item guarda de onde veio (`seq` da tarefa ou a posição na sessão). Quando a evidência passa do
orçamento do modelo, ela é dividida por turno do usuário: cada **trecho** vira um resumo parcial guardado
no diário, e um passo final junta os trechos. O resumo grava até onde leu; **Atualizar** lê só o que veio
depois, mais o resumo anterior.

### Modelo de resumo

Configuração própria, separada da do narrador, com três tipos:

1. **Compatível com OpenAI** (llama-swap, OpenCode Go, OpenRouter, OpenAI...): endereço, modelo e
   credencial. Usa o mesmo cliente do narrador (`live_narration.rs`): as mesmas regras de endereço
   (`http://` só em loopback, senão `https://`, sem redirecionamento), o `x-opencode-session` por chamada,
   a lista de modelos com a marca de saída JSON e os mesmos provedores prontos (Local e OpenCode Go). O
   modelo de resumo pode ser o mesmo do narrador, mas a configuração é separada: o OpenCode Go serve para
   os dois, com um modelo maior no resumo.
2. **Anthropic** (API): modelo e credencial.
3. **CLI** (Claude Code, Codex ou Oh My Pi): a CLI roda pelo adapter dela, sem ferramentas e sem o MCP do
   daemon, com o login que o usuário já tem.

- A credencial tem as mesmas três formas do narrador: **referência** (variável do daemon ou comando), como
  nas conexões ([0013](0013-conexoes-e-skills-no-daemon.md)), ou a **chave salva** num arquivo 0600 em
  `secrets/`, presa ao host, com arquivo próprio, separado da chave do narrador. Sem chave própria para o
  host, vale a do narrador, se for do mesmo host (a mesma conta do OpenCode Go serve aos dois). O valor nunca vai para o
  banco, o log, o argv ou uma resposta da API.
- A chamada HTTP sai do daemon; o core continua sem rede.
- Antes de rodar, o app mostra a estimativa de tokens e de custo (`catalog.rs`) e o usuário confirma.
- Um projeto pode recusar provider externo: aí só o modelo local ou a CLI resumem as tarefas dele.
- A evidência passa por um filtro de segredos antes de ir para qualquer modelo.

### Saída

O resumo é estruturado (JSON com esquema): **pedido**, **feito**, **decisões**, **pendências**,
**arquivos**, **testes** e **riscos**, cada item com a evidência de onde saiu, para o app abrir a origem.
O app mostra em Markdown e exporta como rascunho de descrição de PR ou de commit. Gerar de novo cria uma
versão; as anteriores ficam.

O panorama lê os resumos do período. As tarefas e sessões sem resumo aparecem listadas, com a estimativa
somada, e o usuário escolhe gerar os resumos antes ou usar a evidência compacta delas, mais encurtada.
Formatos: standup, changelog, relatório.

### Onde fica

Uma tabela `journal` no banco do daemon, com o nível (`fala`, `trecho`, `resumo`, `panorama`; no código e na API,
`speech`, `chunk`, `summary` e `overview`), a origem
(tarefa, sessão ou projeto e período), o projeto, o texto (ou o JSON do resumo), a evidência, o modelo e o
host do provedor (para saber depois se aquele texto saiu da máquina), o custo e a data. O texto entra no índice de busca (FTS5). As falas têm retenção configurável; resumos e
panoramas ficam até o usuário apagar.

## Consequências

- O mural carrega as falas recentes ao abrir e deixa de perder o histórico ao recarregar.
- **Gasto:** cada entrada guarda tokens e custo; o diário entra na tela de Uso (origem `journal`) e nos tetos
  diários, global e do projeto, sem os trechos, cujo custo já está no resumo. Por isso `UsageRow.agent` é
  opcional: uma linha do diário feita por API não tem agent, e quem a gerou vai em `provider`.
- **Nenhum gasto sem pedido:** resumo e panorama só rodam por um clique (na tela da tarefa e na da sessão,
  e o panorama na do projeto), depois da estimativa. Não há trabalho em segundo plano novo.
- A qualidade do resumo não depende do narrador: as falas podem faltar (mural fechado) sem buraco no
  resumo. Em troca, a extração da evidência é código a manter por agent: um formato novo de log de uma CLI
  pede ajuste ali, com testes sobre linhas reais, como os de `adapters.rs`.
- **Provider CLI:** roda numa pasta de dados do daemon, fora dos projetos cadastrados, para a sessão que
  ela grava não aparecer como sessão local de um projeto; não vira tarefa no quadro, e o custo fica na
  entrada do diário.
- **Falas de provedor externo:** com o narrador no OpenCode Go, os eventos do lote já saem da máquina hoje;
  gravar a fala não muda isso, só guarda a resposta. A recusa de provider externo por projeto vale para o
  resumo e o panorama; estendê-la ao narrador fica para outra decisão.
- **Privacidade:** com provider externo, a evidência compacta (já sem os segredos que o filtro reconhece)
  sai da máquina; a tela avisa qual provider vai receber. Projetos que recusam provider externo ficam só
  com modelo local ou CLI.
- O diário não alimenta o ai-memory nem outra memória externa; o que for útil para os agents (uma
  ferramenta MCP de busca no diário) é decisão futura.
- O modelo de resumo é configuração do daemon (tabela `settings`), com o valor em uso na aba Sistema; a
  retenção das falas é uma variável `AV_*` com padrão.
