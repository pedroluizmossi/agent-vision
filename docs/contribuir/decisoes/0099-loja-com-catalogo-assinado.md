# 0099. A loja é um catálogo assinado, e o que o pacote faz decide o que ela pergunta

- **Status:** aceita
- **Data:** 2026-12-30

## Contexto

Um tema, um visual do Mundo ou um mascote novo só chegava às pessoas numa versão nova do app. Plugins, skills e servidores MCP têm cada um
o próprio jeito de entrar. A ideia é uma loja só para tudo, começando pela aparência. Depois vêm os textos para os agents, e por último o
que executa código.

## Decisão

- **O catálogo mora num repositório só dele**, o [agent-vision-store](https://github.com/pedroluizmossi/agent-vision-store), sem servidor
  nosso: os pacotes ficam nas releases do GitHub e o índice, no GitHub Pages. Publicar um pacote não pede uma versão do app.
- **Quem garante o pacote é a assinatura, e não o endereço.** O `index.json` é assinado com minisign, como as atualizações do app, e diz o
  SHA-256 de cada pacote. O app traz duas chaves públicas, a em uso e a de reserva (`PUBLIC_KEYS`, em `av_core::packages::catalog`). São do
  minisign 2 (SLH-DSA), que resiste a computador quântico. Sem chave, a loja aparece como ainda não publicada. O `sequence` só cresce, para ninguém servir um catálogo antigo.
- **O índice descreve o pacote inteiro.** As cores de um tema e as medidas de um visual já vêm nele, conferidas pelo core. O pacote só
  acrescenta as imagens, e o app nunca lê o YAML de quem o escreveu.
- **Pacote de aparência é só dado.** Um tema são dez cores, sem CSS. Um visual e um mascote são imagens e medidas. Arquivo a mais, caminho
  para fora, imagem de outro tipo ou cor malformada recusam o pacote inteiro.
- **A pessoa instala o que viu.** O pedido leva o `id` e o SHA-256 que estavam na tela. Se o catálogo mudou, o daemon responde 409.
- **A pasta instalada é o registro**, sem tabela no banco. O pacote é montado ao lado e troca
  de lugar com a versão anterior, que volta se a troca falhar.
- **Experimentar não instala.** O daemon baixa e confere, o app aplica por cima das preferências, e nada é gravado até a pessoa manter.
- **O daemon não consulta a loja sozinho.** Ele pergunta quando o app pede, e o pedido não leva nada de quem usa.
- **A loja pode retirar uma versão.** `revoked` desliga (`disable`) ou só avisa (`warn`), sempre com o motivo. Nada é apagado do computador.

## Consequências

- `liveSkin`, `preset` e `companion` aceitam `pkg:<pacote>/<item>`. O que não está instalado, ou foi retirado, vale como o padrão.
- O tema em uso fica também no `localStorage` (`av.theme`), porque a lista do daemon chega depois da primeira pintura.
- As regras de forma existem nos dois lados: em Python na CI da loja, que mostra o problema a quem publica, e em Rust no app, que não
  confia nela. Um campo novo no índice é ignorado, e um pacote que esta versão não entende fica fora da lista sem derrubar os outros.
- Perder as duas chaves obriga a lançar uma versão do app. Por isso a de reserva fica fora do GitHub.
- Skills, presets, workflows, plugins e MCP pedem outras perguntas antes de instalar, e entram em entregas próprias. Pacote de fora do
  projeto só depois disso.
- A loja é a única origem de fora de quem o app aceita SVG. Ele só aparece como imagem (`blob:`), onde um SVG não executa nada, e a CI da
  loja recusa qualquer coisa além de desenho.
