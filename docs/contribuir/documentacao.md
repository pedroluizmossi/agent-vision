# Guia de documentação

Antes de escrever, identifique a pergunta de quem vai ler. Procure a página do assunto no
[índice](../README.md) e confira o comportamento no código ou no app. Atualize a documentação
no mesmo commit da mudança. Quando o assunto já tiver uma página, edite essa página e preserve
os links para suas seções.

## Onde registrar cada informação

| Pergunta | Fonte principal | Exemplo |
| --- | --- | --- |
| Como realizo uma ação e vejo o resultado? | `docs/guias/` | [Chat](../guias/app/chat.md) |
| O que aconteceu neste fluxo da tela? | Seção **Por dentro** no guia da funcionalidade | [Por dentro do Chat](../guias/app/chat.md#por-dentro-do-chat) |
| Quem executa, armazena ou comunica os dados no sistema? | `docs/conceitos/` | [Arquitetura](../conceitos/arquitetura.md), [Armazenamento](../conceitos/armazenamento.md) |
| Quais estados e transições são possíveis? | Página do ciclo em `docs/conceitos/` | [Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md) |
| Qual é o contrato de um comando, endpoint ou configuração? | `docs/referencia/` | [API REST](../referencia/api-rest.md) |
| Por que tomamos esta decisão? | `docs/contribuir/decisoes/` | [Índice de ADRs](decisoes/README.md) |

Cada fato tem uma fonte. Nas outras páginas, dê o contexto mínimo para o leitor decidir se quer seguir
o link. Use caminhos relativos e títulos estáveis. Ao renomear uma seção, procure referências à âncora
antiga e corrija os links.

## Como escrever um guia de uso

Comece pelo que o usuário quer fazer, indique onde fica o controle e use o rótulo que aparece no app.
Mostre um exemplo com o resultado esperado. Se houver espera, erro ou efeito persistente, explique
o que a pessoa verá e como continuar. Prefira exemplos fictícios e curtos, sem conteúdo de sessões reais.

Em **Por dentro**, escolha uma dúvida do usuário. No Chat, por exemplo,
o que muda se eu editar um arquivo entre a prévia de uma referência e o envio?
As responsabilidades do daemon, o transporte dos eventos e as métricas globais ficam em
[Arquitetura](../conceitos/arquitetura.md). Mantenha uma única entrada **Chat** no menu.

### Um roteiro para pessoas e agents

Abra com a tarefa, o ponto de entrada e os pré-requisitos. Mostre um exemplo curto que funcione
no escopo indicado. Antes de uma ação que grava dados, indique a permissão, a pasta afetada e
o que é reversível. Termine com o resultado observável e uma forma de verificá-lo. Se a operação
falhar, aponte para o sintoma em [Diagnóstico](../agents/recuperacao-de-erros.md).

Use os nomes da tela e os identificadores exatos da CLI ou do MCP. Dê contexto suficiente para
entender uma seção encontrada pela busca. Separe condições em listas ou tabelas quando mudarem
a decisão. Omita etapas que não se aplicam. Confira exemplos no código e identifique simulações.

### Revisar um guia pelo percurso do leitor

Use [Chat](../guias/app/chat.md) como exemplo. A abertura identifica a ação e o lugar onde ela começa.
O guia oferece um pedido que a pessoa pode copiar, mostra o que esperar e explica como continuar
quando o contexto muda. As decisões internas ficam no fim, em **Por dentro**.

<!-- av:static -->

Compare a [abertura antiga do Chat](../imagens/central/chat-antes.png) com o
[guia revisado](../imagens/central/chat-depois.png). Na primeira tela, confira se é possível
identificar onde começar, escolher um exemplo e encontrar a seção seguinte sem perder o menu.

<!-- /av:static -->

Para um tutorial com várias telas, escolha um exemplo que continue fazendo sentido na etapa seguinte.
Em [Primeira tarefa](../comecar/primeira-tarefa.md#do-primeiro-pedido-à-revisão), o leitor identifica
um arquivo, pede uma alteração isolada e confere a entrega. Separe operações destrutivas dos comandos
que a pessoa pode copiar em sequência. Nas referências, comece pela consulta que a página resolve.

## Markdown e MDX na central

O arquivo `.md` em `docs/` é a página que o GitHub e o app compartilham. Escreva nele o conteúdo
que precisa fazer sentido sem JavaScript. Para diagramas estáticos, use Mermaid no Markdown.
Use MDX quando selecionar ou comparar opções ajudar o leitor a entender o exemplo.

### Publicar uma página na central

Crie o Markdown no assunto correto e adicione um link no índice pertinente. Para aparecer no menu,
a página precisa de um cabeçalho YAML no início do arquivo. O título principal continua no Markdown.
Um guia novo com componentes existentes exige apenas arquivos em `docs/`.

Exemplo de uma página chamada `docs/guias/app/revisar-diff.md`:

```markdown
---
id: revisar-diff
title_en: Review a diff
category: work
order: 75
icon: FileDiff
keywords: [alterações, arquivos, revisão, review]
---

# Revisar um diff

Abra uma tarefa com edições e selecione o nome de um arquivo para conferir a mudança.
```

| Campo | Como preencher |
| --- | --- |
| `id` | Identificador estável e único com letras minúsculas sem acento, números e hífens. |
| `title` | Opcional. Rótulo curto em português quando o título `#` for longo. |
| `title_en` | Rótulo em inglês para o mesmo guia. O app sinaliza que o texto base está em português. |
| `category` | Chave de [categorias.yaml](../categorias.yaml). Para criar um grupo, inclua os dois idiomas e o campo `icon` com um ícone do Lucide. A ordem dos grupos segue o arquivo. |
| `order` | Inteiro para ordenar a página no grupo. Prefira intervalos de dez. O desempate usa o ID. |
| `icon` | Exportação de `lucide-react`, por exemplo `MessagesSquare`. O padrão é `BookOpen`. |
| `keywords` | Lista opcional de sinônimos em português e inglês para a busca e a paleta. |
| `routes` | Lista opcional dos caminhos do roteador, por exemplo `["/chat", "/chat/$taskId"]`. Omita o `#` e os parâmetros de busca. |
| `panels` | Lista opcional de IDs de janelas de ferramentas, por exemplo `[console]`. |

Cada rota e cada painel apontam para um único guia. Para reaproveitar uma página, acrescente o caminho
ou o painel ao cabeçalho dela. O livro global e o menu de opções usam esse vínculo. Um componente pode
abrir um assunto com a ação `runAction("help.docs", "chat", "button")`. Preserve a tela e o rascunho
de quem abriu a documentação.

Todas as páginas de `docs/guias/app/` entram no menu. Nas outras pastas, o Markdown sem cabeçalho continua
acessível por links relativos. Mantenha esses links válidos para quem lê pelo GitHub. O Vite gera o
índice em memória a partir dos cabeçalhos. A busca da central carrega o texto das seções Markdown
do catálogo na primeira consulta. Mantenha os termos importantes no texto, pois exemplos MDX,
diagramas alternativos e trechos exclusivos do repositório ficam fora desse índice. Evite manter listas de páginas, rotas ou ícones no frontend.

### Site

O [site do projeto](https://pedroluizmossi.github.io/agent-vision/docs/) publica todas as páginas de `docs/`.
A pasta `site/` tem só a página inicial, os modelos e o gerador (`build.mjs`): o conteúdo é lido de `docs/` a
cada build e nada gerado entra no git. Um push na `master` que mexa em `docs/` ou em `site/` publica de novo
(`.github/workflows/pages.yml`).

- A navegação começa pelo catálogo do app, com ícones, títulos curtos, categorias e ordem compartilhados.
  O restante segue o [índice](../README.md). As decisões ficam no [índice delas](decisoes/README.md).
- Os cartões, passos, exemplos, avisos e detalhes usam o MDX em português. Um bloco `Compare` vira
  uma tabela com todos os exemplos. O mapa interativo de arquitetura só existe no app.
- O link **Markdown** abre a página sem front matter, com links absolutos para uso fora do site.
  O build publica `llms.txt` (guias), `llms-full.txt` (texto completo) e `docs/index.json`
  (títulos, categorias, palavras-chave, URLs e âncoras). Essas versões usam o Markdown sem os blocos MDX.
- O build falha com um link ou uma âncora inexistente.

Para ver o site no seu computador, em `site/`, rode `pnpm install`, `pnpm build` e `pnpm preview`, e abra
`http://localhost:4173`.

### Adicionar um bloco interativo

1. Insira o marcador em uma linha própria entre parágrafos completos. Cada trecho é renderizado
   separadamente. Evite dividir listas, tabelas, blocos de código ou definições de links. Mantenha a
   conclusão útil para quem lê fora do app.
2. Para um exemplo traduzido, crie `docs/interativos/<nome>.pt.mdx` e `<nome>.en.mdx` com a mesma
   estrutura. Se os componentes já se traduzem e não há texto editorial, use um único `<nome>.mdx`.
   Use letras minúsculas sem acento, números e hífens. Cada marcador precisa de uma dessas opções.
3. Use os componentes disponíveis em `app/src/docs/blocks.tsx` diretamente, sem imports de arquivos
   do app. O MDX contém os exemplos. A apresentação, os controles e o estado ficam nos componentes.
   Só um novo tipo de interação exige implementar e registrar um componente React.
4. Reserve o MDX a arquivos revisados em `docs/interativos/`. Não compile conteúdo de projetos,
   mensagens, plugins ou respostas da API como código.

Por exemplo, para incluir o mapa, o Markdown de [Arquitetura](../conceitos/arquitetura.md) usa:

```markdown
<!-- av:interactive arquitetura -->
```

O arquivo [arquitetura.mdx](../interativos/arquitetura.mdx) contém `<Architecture />`. Uma página pode incluir
vários blocos. Preserve a ordem dos exemplos e as referências ao código em ambos os idiomas.

### Mapa de arquitetura

Edite os dados em [diagramas/arquitetura](../diagramas/arquitetura/). O app importa o JSON no build.

1. Em [mapa.json](../diagramas/arquitetura/mapa.json), posicione os IDs em `views.*.rows`. Um ponto
   reserva uma célula vazia. Em `nodes`, informe o nome, a camada, o ícone, as descrições em português
   e inglês e, se necessário, o guia relativo a `docs/` e a visão aberta ao aprofundar.
2. Em [conexoes.json](../diagramas/arquitetura/conexoes.json), use os IDs dos diagramas do app e
   do daemon em [fontes](../diagramas/fontes/). O mapa reaproveita a origem e o destino das setas
   e o primeiro arquivo de cada componente. Defina `from` e `to` para conexões novas e `source`
   para arquivos novos ou movidos. A seta aparece onde os dois componentes estiverem presentes.
3. Confira as ligações e os exemplos no código atual. Rode o teste de documentação e abra cada
   visão para verificar se os rótulos e as setas ficam legíveis.

### Exemplos e alternativas estáticas

- Use `Compare` para trocar um exemplo mantendo as mesmas três colunas. Veja
  [persistencia.pt.mdx](../interativos/persistencia.pt.mdx) e
  [persistencia.en.mdx](../interativos/persistencia.en.mdx). Cada `Sample` inclui um rótulo, três
  valores, o caminho do código a partir da raiz e uma interpretação do resultado.
- Escreva diagramas em blocos de código com a linguagem `mermaid`. A central renderiza o
  desenho com as cores do app e oferece zoom e tela cheia. Para apresentar o desenho original
  como alternativa a uma interação, envolva o bloco entre `<!-- av:diagram -->` e
  `<!-- /av:diagram -->`, cada marcador em linha própria. O GitHub mostra o desenho normalmente.
- Reserve `<!-- av:static -->` e `<!-- /av:static -->` para trechos exclusivos do repositório,
  como links para arquivos HTML locais. Deixe títulos e conclusões fora desses marcadores.

### Componentes dos guias

Use os exemplos de [Chat](../interativos/chat-exemplos.pt.mdx) e seus [cartões](../interativos/chat-guias.pt.mdx)
como ponto de partida. Os blocos complementam o Markdown na central. Mantenha as instruções essenciais no guia.

- `Steps` numera os filhos `Step` pela ordem de leitura.
- `Examples` recebe o nome do grupo em `label`. Cada filho `Example` usa um `label` único para a aba.
- `Snippet` mostra e copia o texto de `value`. Use `label` para identificar o exemplo e `language` para a linguagem do código.
- `Callout` usa `label` como título e `tone` para escolher entre `tip`, `info`, `warning`, `danger` e `success`.
- `Expand` mostra o conteúdo ao abrir o botão com o texto de `label`.
- Em `GuideCards`, cada `GuideCard` recebe em `topic` o ID do guia. Escreva uma descrição curta dentro do cartão.
  O título e o ícone vêm do catálogo.

### Dados reais

Para dados reais, identifique o escopo, a frequência de atualização e o estado indisponível.
Reutilize os hooks de `app/src/lib/daemon.ts` e o cache do TanStack Query. Consulte apenas o necessário
enquanto a página estiver aberta. Nunca mostre segredos ou mensagens privadas em uma demonstração.

## Verificação antes de concluir

- Leia o Markdown sem o app. Confira caminhos, âncoras e o sentido do exemplo sem a interação.
- No app, abra o guia pela tela e pelo menu. Teste a busca, os links internos, a volta, o teclado,
  uma janela estreita e os dois idiomas.
- Em `app/`, rode `pnpm vitest run src/documentation.test.ts`. O CI executa o mesmo teste. Ele verifica
  links locais e âncoras, cobertura de rotas e painéis, componentes, traduções das interações e referências
  do mapa. O índice rejeita campos obrigatórios ausentes, categorias desconhecidas e IDs ou vínculos repetidos.
- Para mudanças na central, atualize o teste da interação. Em `app/`, rode `pnpm typecheck` e apenas
  os testes relacionados. Para o Chat, use `pnpm vitest run src/panel.agent.test.tsx`. Para o menu
  e o acesso contextual, use `pnpm vitest run src/tool-windows.agent.test.tsx src/palette.agent.test.tsx`.
  Ao mudar MDX ou a configuração do Vite, valide também `pnpm build`.
- As referências de CLI, MCP e atalhos são geradas. Siga os comandos de regeneração do
  [AGENTS.md](../../AGENTS.md#convenções). Confira também a cobertura de rotas em
  [API REST](../referencia/api-rest.md) e de variáveis em [Ambiente](../referencia/ambiente.md)
  quando mudar esses contratos.
