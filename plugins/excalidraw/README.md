# Excalidraw

Plugin oficial do agent-vision para criar e editar quadros visuais compatíveis com o formato `.excalidraw`, usando o **Host de MCP Apps** (`ui://excalidraw/board.html`).

## Recursos

- **Editor visual isolado** no app (barra lateral, janela do workbench e navegação) rodando em iframe `sandbox="allow-scripts"` sem acesso à rede nem ao token mestre.
- **Formato `.excalidraw` v2**: exporte e importe arquivos compatíveis com Excalidraw e Obsidian Excalidraw.
- **Ferramentas MCP para agents**: `list_boards`, `get_board`, `create_board`, `update_board` e `delete_board`.
