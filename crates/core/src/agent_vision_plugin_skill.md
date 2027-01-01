---
name: agent-vision-plugin
description: Cria, altera ou conserta um plugin do agent-vision (AV) pela CLI `av`, e o deixa instalado para o usuário revisar e ligar. Use quando o usuário pedir um plugin, uma tela, um painel ou uma ferramenta nova para o agent-vision. Não serve para plugins de outros programas.
---

# Plugin do agent-vision

Vale também dentro de uma tarefa do agent-vision. Você escreve e instala. **Quem liga é o usuário**: nunca rode
`av plugin enable`, nem ligue pela API. Ligar é ele aceitar que o código rode no computador dele. Dentro de uma tarefa, o
`av plugin install` já mostra a ele o cartão **Revisar e ligar**, com as permissões e o código.

## Antes

- O `av` está no PATH de quem instalou o app. Se não estiver, use a cópia que o app mantém: `%APPDATA%\agent-vision\bin\av.exe` no
  Windows, `~/.local/share/agent-vision/bin/av` no Linux.
- Combine o que o plugin faz e o que ele precisa alcançar: rede, tarefas, arquivos. Na dúvida, pergunte.
- Os detalhes ficam no guia, que vale mais que a sua memória. Leia a parte que for usar:
  - escrever: https://pedroluizmossi.github.io/agent-vision/docs/guias/escrever-um-plugin.html
  - manifesto e protocolo: https://pedroluizmossi.github.io/agent-vision/docs/referencia/plugins.html
  - telas e extensões: https://pedroluizmossi.github.io/agent-vision/docs/referencia/extensoes.html

## Passos

1. **Gerar.** `av plugin new <id> --lang ts --contributes tools --dir <pasta>`. Em `--contributes` vão `tools`
   (ferramentas para os agents), `screen` (tela própria), `events` e `work-items`, separados por vírgula. O comando cria
   `<pasta>/<id>`: escolha um lugar fora do repositório em que está, a não ser que o usuário queira o plugin nele.
   O `/usr/bin/node` do `plugin.toml` gerado vale também no Windows: o agent-vision acha o `node.exe`.
   - Linguagem: `ts` pede Node 22.18 ou mais novo; `python`, o Python 3; `rust`, o compilador. Use a que estiver
     instalada, nessa ordem, ou a que o usuário pedir. Em Rust, copie o compilado para `bin/plugin` (no Windows,
     `bin/plugin.exe`).
2. **Escrever.** Troque o exemplo do modelo, a `description` e as `permissions` do `plugin.toml`. Peça só o que o
   código usa: `network = false` e `scopes = []` quando der. Segredo vai em `[[secrets]]`, nunca no código.
3. **Conferir.** `av plugin validate <pasta>/<id>` até passar. No Linux, rode também `av plugin check --run <pasta>/<id>`, que
   abre o plugin no sandbox. No Windows não há sandbox, e o `check` só confere: o primeiro teste é depois de o usuário ligar.
4. **Instalar.** `av plugin install <pasta>/<id>` copia o plugin e não o liga. Para trocar uma versão que já está lá, some
   `--yes`. Só instale por cima de um plugin que você fez a pedido do usuário.
5. **Entregar.** Diga o que o plugin faz, o que ele pede e por quê, e onde ligar: no cartão da conversa ou em
   **Configurações → Plugins**, no app.
   No Windows, avise que ele roda sem sandbox, com o mesmo acesso do usuário. Dê um exemplo de pedido ou de clique para ele
   testar.
6. **Depois de ligado.** `av plugin ls` mostra o estado e `av plugin logs <id>`, os erros. Corrija na pasta de origem,
   confira e instale de novo.

## Cuidados

- Com rede, escopos ou extensões, toda mudança no código pede nova aprovação. Junte as correções numa instalação só.
- No Windows, trocar um plugin ligado pode falhar com "arquivo já está sendo usado". Rode `av plugin disable <id>`,
  instale de novo e peça ao usuário para ligar.
- Ferramentas novas chegam só às tarefas abertas depois, e o plugin precisa estar no preset ou oferecido às tarefas
  sem preset. A tela abre assim que o plugin é ligado.
- A saída padrão do processo é do protocolo: use o log do SDK, nunca `print` ou `console.log`.
- Não diga que funciona antes de ver o plugin rodando. Separe o que foi conferido do que falta testar.
