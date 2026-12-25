# 0029. Imagens das ferramentas são arquivos da tarefa, não texto

- **Estado:** aceita
- **Data:** 2026-12-05

## Contexto

Uma ferramenta pode devolver imagem: o `Read` do Claude Code num PNG, o screenshot de um servidor MCP, o print
do navegador. As três CLIs mandam a imagem em base64 dentro do resultado da ferramenta: o Claude Code como bloco
`{type: image, source: {type: base64, media_type, data}}` e o MCP e o Oh My Pi como `{type: image, data,
mimeType}`.

Até aqui o adapter juntava os blocos do resultado em texto (`content_to_string`), e um bloco sem `text` virava o
JSON dele, com o base64 inteiro. O `truncate` cortava em `AV_TOOL_OUTPUT_CHARS`, e o banco guardava 16 mil
caracteres de base64 inútil. A conversa mostrava isso como texto, e nenhuma imagem aparecia.

O Claude Desktop (18.35363.2, lido no pacote com o REA) trata a imagem como dado próprio: o resultado da
ferramenta ganha `outputImages`, mostrado em miniatura (até 4, com altura máxima) e num visualizador com zoom.
Imagens grandes saem da memória da tela e voltam por um handle que o processo principal resolve relendo o
transcript da CLI.

## Decisão

- **O adapter separa a imagem do texto.** `EventKind::ToolResult` ganha `images: Vec<ToolImage>`; o texto fica só
  com os blocos de texto. Os bytes vão em `ToolImage.data`, que não é serializado (`serde(skip)`) e por isso
  nunca chega ao banco, ao barramento nem ao app. Passando de 8 imagens numa chamada (`MAX_TOOL_IMAGES`), a
  sobra vira uma nota no texto.
- **O `Runner` grava os bytes antes do evento ir ao banco** (`Manager::keep_tool_images`, também na saída
  atrasada da sessão viva), na pasta de anexos da tarefa, com o nome `<32 hex do SHA-256>-ferramenta.<ext>`. O
  tipo sai da assinatura dos bytes (PNG, JPEG, GIF, WebP), não do que a ferramenta disse; o resto fica de fora,
  como o que passa de `MAX_ATTACHMENT_BYTES`. A mesma imagem na mesma tarefa vira um arquivo só.
- **O app busca pela rota dos anexos** (`GET /api/tasks/{id}/attachments/{name}`), que já confere o nome, manda
  `nosniff` e pede o token. Não há rota nova, e apagar a tarefa apaga as imagens junto.
- **A conversa mostra miniaturas abaixo da ferramenta, à vista mesmo com o bloco fechado**, e um visualizador
  com tamanho real e navegação entre as imagens da chamada. A preferência **Imagens das ferramentas** as põe só
  dentro da ferramenta.

## Consequências

- O banco deixa de guardar base64 de imagem, e o evento continua pequeno.
- Evento antigo continua lendo (`images` tem `default`), e evento sem imagem serializa igual ao de antes.
- A imagem do usuário passa a ser conferida pela assinatura também: uma extensão de imagem com outro conteúdo é
  recusada.
- A conversa aberta no terminal (lida do histórico da CLI) mostra só `[imagem]`: ela não passa pelo `Runner`.
- O `image_view` do Codex (o agent olhando um arquivo da pasta) continua sem imagem: o item traz um caminho, e
  ler arquivo da pasta de trabalho pede a mesma leitura confinada dos perfis de serviço.
- O `image_gen` do Codex não aparece no `codex exec --json` (só no arquivo da sessão, com o PNG em base64 numa linha
  de megabytes). O adapter lê, no `after_turn`, as imagens de `generated_images/<sessão>/` gravadas desde o começo
  do turno (`sessions::codex_generated_images`, sem seguir link), e o `Runner` as emite como a ferramenta
  `image_gen`, pelo mesmo caminho das outras. Elas entram depois da resposta do turno.
- **Antigravity (2026-12-22):** o `read_file` dele não manda os bytes, só o caminho nos parâmetros. O adapter o põe em
  `ToolImage.source_path` (também fora do banco e do app), e o `Manager` lê o arquivo na hora do evento
  (`manager/local_images.rs`), só das pastas da tarefa e da conversa, sem seguir link. Copiar, em vez de servir o caminho
  sob demanda, mantém a imagem depois que o rascunho some e não cria rota que lê um caminho dito pelo agent. A leitura do
  Codex (`image_view`) pode usar o mesmo caminho. Vídeo e arquivos citados por comandos do shell ficam de fora.
- **Imagem citada na resposta (2026-12-25):** o agent gravava um GIF em `/tmp` e citava o caminho, que a conversa não abre.
  A pasta de anexos da tarefa também vale para a imagem citada (`file-image?attachments=true`, com a mesma leitura sem
  seguir link), e o prompt de sistema da tarefa do usuário manda copiar para lá. `/tmp` continua fora: é de toda a máquina.

## Alternativas consideradas

- **Guardar o base64 no evento e mostrar como `data:`.** Mantinha o banco inchado, e a CSP do app (`img-src
  'self' blob:`) não carrega `data:`.
- **Handle que relê o transcript da CLI, como o Claude Desktop.** Depende do formato do histórico de cada CLI e
  não vale para o Codex e o Oh My Pi; o arquivo na pasta de anexos é mais simples e serve às três.
