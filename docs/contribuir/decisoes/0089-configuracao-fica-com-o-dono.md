# 0089. A configuração fica com o dono dela, e a janela se adapta à largura

- **Estado:** aceita e implementada na seção CLIs; as outras seções seguem nos próximos PRs
- **Data:** 2026-12-30

## Contexto

O que era do Claude Code estava em quatro seções: Agents e modelos, Contas, Aparência e Sistema. Das 28 seções, 13 tinham só uma ou
duas entradas. O leiaute compacto só entrava abaixo de 640 px de tela, e a janela do app não fica menor que 720: ali a lista ocupava
256 px e espremia o conteúdo.

## Decisão

1. **O que é de uma CLI só fica na página dela**, em CLIs: modelo padrão, modelos bloqueados, compactação, contas, Code Mode, ligação com o agent-vision,
   rosto e instalação. O que vale para todos fica na seção. A página só mostra o que aquele agent tem.
2. **O registro diz de quem é** (`agent` em `SETTINGS` e em `SYSTEM_FIELDS`). A busca, a paleta e a lista "Atenção" chegam à página por ele.
3. **O leiaute segue a largura da janela de Configurações**, que o usuário redimensiona, e não a da tela: lista, faixa de ícones ou uma página
   por vez.
4. **A página de um agent abre sozinha** (`solo` em `app.settings`) quando o pedido vem da conversa.
5. **O que impede o uso vem primeiro.** A ligação com o agent-vision abre a página e vira alerta, com o botão que resolve, quando falta algo.
   A instalação fica numa linha e, com problema, abre e sobe acima dela. O que vem de variável `AV_*` continua só para leitura.

## Consequências

- Agent novo ganha a página pelo `AGENT_LABEL`; o que for só dele entra com `agent` no registro.
- A página usa um formato só: grupos (`SettingsGroup`) de linhas com rótulo à esquerda e controle à direita (`SettingLine`). A explicação é uma frase
  curta; a ressalva vai no "?" ao lado do nome (`help`).
- "Restaurar padrões da seção", em CLIs, não mexe no que é de cada uma.
- A seção não se chama Agents porque esse nome já é da tela dos presets.
- As outras seções serão reunidas em nove áreas: CLIs, Conversa, Trabalho, Ferramentas, Aparência, App, Extensões, Segurança e Sistema.

## Alternativas consideradas

- **Uma aba por assunto dentro do agent.** São poucas opções por agent, e as abas esconderiam metade delas.
- **Medir a largura em JavaScript.** As container queries do CSS fazem o mesmo sem estado nem piscar ao redimensionar.
