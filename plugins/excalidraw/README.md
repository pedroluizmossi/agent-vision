# Excalidraw

Plugin oficial do agent-vision para criar e editar quadros visuais compatíveis com o formato `.excalidraw`, usando o **Host de MCP Apps** (`ui://excalidraw/board.html`).

## Recursos

- **Editor visual isolado** no app (botão na faixa de ferramentas; dá para pôr no menu do topo) rodando em iframe `sandbox="allow-scripts"` sem acesso à rede nem ao token mestre.
- **Formato `.excalidraw` v2**: abra no editor arquivos do Excalidraw e do Obsidian Excalidraw. O iframe isolado não pode baixar arquivos, e por isso o editor não tem o botão de exportar: cada quadro já é um arquivo `.excalidraw`, em `boards/` na pasta de dados do plugin.
- **Ferramentas MCP para agents**: `list_boards`, `get_board`, `create_board`, `update_board`, `add_image`, `duplicate_board`, `rename_board`, `delete_board` e `get_board_image`.
- **Setas presas**: o agent liga duas formas pelos ids (`from` e `to`), e a seta acompanha a que se mover, no editor ou por ele.
- **Molduras e grupos**: `frame` com `children` se ajusta ao que tem dentro e leva tudo junto; `groupIds` agrupa.
- **Imagens da tarefa**: `add_image` põe no quadro um arquivo da pasta da tarefa, de até 4 MB. O plugin não lê a pasta: recebe só a imagem que o agent escolheu.
- **Edição junto com os agents**: se você e um agent mudam o mesmo quadro, de cada elemento fica a versão mais nova. A atividade de um agent em outro quadro só atualiza a lista.

## Limites

- A seta em cotovelo só é traçada pelo editor: quando o agent move uma forma ligada a ela, ela fica onde estava.
- Um quadro guarda até 32 MiB com as imagens.
- `get_board` não traz o conteúdo das imagens e, num quadro grande, omite os pontos dos traços à mão (`points_omitted`).
- `get_board_image` devolve a última imagem feita com o quadro aberto no app, e avisa quando ela é de uma versão anterior. Num quadro de milhares de elementos, a imagem nova espera alguns segundos sem edição.
- O elemento apagado continua marcado no arquivo por um dia, para uma tela aberta com a versão antiga não o trazer de volta.
- As fontes do desenho vão embutidas, menos a de chinês, japonês e coreano (13 MB): esses caracteres usam a fonte do sistema.

## Mudar a interface

`ui/board.html` e `THIRD_PARTY_NOTICES.txt` são gerados a partir de `ui-src/`: não os edite. Depois de mexer em `ui-src/`, rode na raiz do repositório e commite o resultado:

```sh
(cd plugins/excalidraw/ui-src && pnpm install --frozen-lockfile && pnpm build)
node --test plugins/excalidraw/tests/*.test.ts
python3 scripts/plugin-catalog.py
```

O `pnpm build` confere os tipos antes. A lógica de abrir e gravar fica em `ui-src/src/session.ts`, sem React, e é coberta por `tests/session.test.ts`. As setas, as molduras e o tamanho das imagens ficam em `layout.ts`.
