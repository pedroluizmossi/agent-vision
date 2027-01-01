# Consumo de CPU e memória

Por que o app chegou a gastar meio núcleo de CPU parado, travar a cada clique e passar de 500 MB de RAM, o que foi feito e o que
não tem como melhorar por este caminho. Leia antes de pôr uma animação que fica na tela ou de mexer no começo
do `main` do app ou da CLI. Os números são de dezembro de 2026. Salvo onde se diz outra coisa, vêm de uma máquina só (Ubuntu,
WebKitGTK), com o perfil de dados copiado para uma pasta temporária.

## CPU: a bolinha de "rodando"

**Sintoma.** Com uma sessão ativa no **Ao vivo**, o processo que desenha a tela ficava em 44% a 52% de um
núcleo sem ninguém mexer no app.

**Causa.** A bolinha de "rodando" usa `animate-pulse`, que muda a opacidade em todo quadro, umas 60 vezes por
segundo, e no app do Linux cada quadro custava caro: o DMA-BUF estava desligado (próxima seção), e a janela era
redesenhada e copiada a cada um.

**Como a causa foi isolada.** Um fator por vez, na mesma tela:

| Variação | CPU |
|---|---|
| Como estava | 52% |
| Sem o tema de vidro | 40% |
| Sem a animação | 14% |
| Tela Início, sem animação | 0% |

O vidro pesa, mas é a animação que faz a janela ser redesenhada sem parar.

**Correção.** `--animate-pulse` (`app/src/index.css`) anda em degraus, `steps(4, end)`: o pulso continua
visível e a tela é redesenhada poucas vezes por segundo, não 60. Trocar a variável do Tailwind corrige todos os
lugares que usam a classe, sem tocar em nenhum componente. No mesmo cenário, o consumo foi de 44% para 9% a 13%.

**O que fica em aberto.** A medição oscila com o que a tela recebe do daemon. Numa rodada a versão nova marcou
39%, e o motivo não foi investigado.

**Para código novo.** Animação infinita que fica na tela por horas usa `animate-pulse` ou anda em degraus.
Animação curta, de entrada ou de resposta a um clique, pode ser contínua.

## Travadas ao usar: a aceleração desligada

> **Histórico.** Esta seção vale para o app com WebKitGTK. Desde a troca para o Tauri 3 com CEF (ver
> [Wayland e NVIDIA](../guias/app/README.md#wayland-e-nvidia)), o app não usa mais essas variáveis nem a opção
> **Aceleração de vídeo**.

**Sintoma.** Parado, o app ficava em 0% de CPU e o daemon respondia em 3 ms, mas abrir um diálogo, a paleta ou outra
tela dava uma travada. Aparece mais em monitor grande: o caso medido é um Intel com 3440x1440 a 100 Hz e o tema
de vidro, que desfoca o fundo.

**Causa.** O app definia `WEBKIT_DISABLE_DMABUF_RENDERER=1` em toda placa que não fosse NVIDIA. O DMA-BUF é o
caminho que entrega o quadro ao compositor sem tirá-lo da placa de vídeo; sem ele, cada quadro (uns 20 MB nessa
resolução) passa pela memória comum. A opção veio da primeira versão, para fugir do `Error 71` do Wayland, que é
do driver NVIDIA. O caso da NVIDIA depois ganhou um desvio melhor, e os outros drivers ficaram com o antigo.

**Medição.** Oito ações (trocar de tela, abrir e fechar a paleta e o Delegar, mover o mouse), em duas rodadas de ordem
inversa, com o intervalo entre quadros visto pela página:

| Variação | Pior quadro, mediana | Quadros acima de 50 ms |
|---|---|---|
| Sem DMA-BUF, tema de vidro (como estava) | 175 a 180 ms | 22 e 25 |
| Com DMA-BUF, tema de vidro | 57 a 70 ms | 12 e 9 |
| Sem DMA-BUF, tema comum | 82 a 87 ms | 25 e 28 |
| Com DMA-BUF, tema comum | 50 a 62 ms | 5 e 9 |

**Correção.** Fora da NVIDIA o app não mexe mais no renderizador (`webkit_render_defaults`). Quem tiver problema de
vídeo volta ao caminho antigo em **Configurações → Geral → Aceleração de vídeo**, ou com
`WEBKIT_DISABLE_DMABUF_RENDERER=1` no ambiente.

**O que fica em aberto.** Só uma placa Intel foi medida; AMD não.

## Engasgo ao arrastar uma divisória: o vidro

**Sintoma.** Com a aceleração ligada o app ficou fluido, menos ao mudar a largura de uma janela, e só no tema de
vidro. O processador ficava quase parado: o peso era da placa de vídeo.

**Causa.** A cada passo do arraste os painéis mudam de tamanho, e o desfoque, o degradê e a sombra de cada um são
repintados na área inteira. Nenhum pesa sozinho; tirar só o desfoque ou só a sombra quase não mudava nada.

**Medição.** Cem passos de mouse numa divisória, em quadros por segundo:

| Variação | Início | Quadro | Chat |
|---|---|---|---|
| Vidro, como estava (4 rodadas) | 12 a 17 | 20 a 30 | 23 a 43 |
| Vidro, sem os três efeitos ao arrastar | 35 | 54 | 62 |
| Tema comum | 33 | 61 | 62 |

**Correção.** O `Resizable` põe `data-dragging` no grupo durante o arraste, e uma regra em `app/src/index.css` tira os
três efeitos dos painéis enquanto ele está lá. A cor do painel fica, e tudo volta ao soltar. O painel de detalhes da
conversa, que tem alça própria, põe o mesmo atributo.

**O que fica em aberto.** A tela Início não passa de 35 quadros nem no tema comum: ali o custo é reorganizar o próprio
conteúdo. Com uma foto de fundo, ela aparece nítida atrás dos painéis enquanto se arrasta. O arraste do painel de
detalhes não foi medido.

## Muitas conversas abertas no Canvas: regras `:has()` e partes redesenhadas

**Sintoma.** No Canvas do **Ao vivo**, com vários [chats abertos nos cartões](../guias/app/ao-vivo.md#chat-no-cartão) recebendo texto ao mesmo
tempo, a tela caía para 28 quadros por segundo com 20 conversas curtas e 12 com longas. Arrastar um cartão ficava em 14 com 10 chats.

**Causas e correções**, na ordem em que foram medidas:

1. **Estilos recalculados na página inteira.** O Chromium junta num conjunto só o que está abaixo de todo `:has()` que não é do próprio
   alvo (`x:has(y) > z`). Basta uma regra dessas terminar em `[data-slot]` para cada elemento novo invalidar todos os que têm esse
   atributo. Eram 27 regras, quase todas no `web.css` do ui-sdk, e **uma só já custa quase o mesmo que todas**. A compilação do app troca
   essas regras por outras equivalentes, escritas por irmão ou filho (`app/build/narrow-has.ts`, que diz o papel de cada uma).
2. **Mensagem inteira redesenhada a cada trecho.** O texto novo refazia o Markdown de todas as partes anteriores da resposta. Cada
   texto e cada ferramenta agora só se redesenham quando mudam (`TextPart` e `ToolActivity`).
3. **Todos os cartões redesenhados a cada passo do arraste.** Arrastar só muda os lugares, e o cartão agora ignora a posição
   (`LiveCanvas.tsx`).

| Mudança, somada às anteriores | 20 curtas | 20 longas | Arrastar com 10 curtas |
|---|---|---|---|
| Como estava | 28 | 12 | 14 |
| Regras `:has()` | 39 | 27 | 36 |
| Partes que não mudam | 44 | 38 | 36 |
| Cartões ao arrastar | 42 a 46 | 39 | 50 a 52 |

**Antes e depois**, com todas as conversas escrevendo uns 17 trechos por segundo (Chrome, janela de 1600 × 1000, dezembro de 2026):

| Conversas | Chats | Quadros por segundo | Arrastar | Zoom | Digitar: mediana / p95 |
|---|---|---|---|---|---|
| Curtas | 1 | 60 → 60 | 34 → 60 | 60 → 60 | 17 / 27 → 17 / 20 ms |
| Curtas | 5 | 53 → 60 | 21 → 57 | 56 → 60 | 29 / 77 → 17 / 29 ms |
| Curtas | 10 | 39 → 60 | 14 → 52 | 46 → 60 | 54 / 172 → 19 / 29 ms |
| Curtas | 20 | 28 → 46 | 8 → 41 | 24 → 48 | 272 / 634 → 44 / 87 ms |
| Longas | 1 | 60 → 60 | 30 → 60 | 60 → 60 | 19 / 36 → 17 / 21 ms |
| Longas | 5 | 41 → 60 | 13 → 56 | 45 → 60 | 52 / 165 → 15 / 27 ms |
| Longas | 10 | 28 → 55 | 7 → 48 | 22 → 59 | 106 / 495 → 18 / 30 ms |
| Longas | 20 | 12 → 39 | 3 → 23 | 10 → 39 | 1092 / 1862 → 48 / 116 ms |

As curtas têm uns 330 elementos por conversa, e as longas, uns 1.000. Uma medição varia cerca de 10% para a outra.

**Com linhas entre equipes.** Com oito linhas no desenho, que desviam dos chats, e as pontas delas calculadas sem medir o cartão a cada passo do arraste:

| Conversas | Chats | Quadros por segundo | Arrastar | Zoom | Digitar: mediana / p95 |
|---|---|---|---|---|---|
| Curtas | 10 | 59 | 59 | 60 | 17 / 29 ms |
| Curtas | 20 | 48 | 56 | 43 | 31 / 77 ms |
| Longas | 10 | 55 | 57 | 59 | 17 / 25 ms |
| Longas | 20 | 41 | 27 | 41 | 40 / 168 ms |

**O que não ajudou.** `content-visibility: auto` nas partes da resposta em andamento rendeu num teste com a página parada, mas não com o
texto chegando. Tirar o desfoque, os cantos ou o minimapa também não mudou nada.

**O que fica em aberto.** Com 20 conversas, o que sobra é o navegador reorganizar as camadas da página a cada quadro. O app com CEF e o
Windows não foram medidos.

**Para código novo.** Num `:has()` que não é do próprio alvo, termine o seletor numa classe ou num id. `narrow-has.test.ts` acusa o
que voltar a custar à página inteira e avisa se o ui-sdk mudar.

**Medir de novo.** `node scripts/medir-chats.mjs`, em `app/`, sobe daemon, CLI falsa e Chrome próprios, mede e apaga tudo. Com `--dist`, mede um
build pronto, para comparar duas versões.

## Memória: páginas livres que não voltavam

**Sintoma.** Depois de umas 2 horas de uso, o processo do app, que hospeda o daemon, tinha 201 MB na RAM e mais
65 MB no swap, quase tudo memória anônima, muito acima do que o daemon precisava.

**Causa.** O daemon lê históricos grandes em muitas threads. O alocador da glibc abre uma arena (um bloco próprio
de memória) para cada thread, até 8 por núcleo, e as páginas livres de cada uma tendem a ficar com o processo.
Além disso, o limite a partir do qual um bloco volta direto para o sistema sobe sozinho quando o programa libera
blocos grandes, e os próximos deixam de voltar. Não é vazamento: a memória está livre, só que presa no processo.

**Correção.** `av_core::memory::limit_allocator` fixa duas arenas e o limite de 128 KB. Definir o limite desliga
o ajuste automático. Ela roda na primeira linha do `main` do app e da CLI, antes de existir outra thread: por isso
o `main` da CLI não é mais `#[tokio::main]`, que abriria as threads do runtime antes. As variáveis `MALLOC_*` do
usuário continuam valendo. Com a mesma carga, o daemon foi de 44 a 47 MB para 20 MB.

**Por que não outro alocador** (jemalloc, mimalloc): seria uma dependência nativa a mais para resolver o que dois
parâmetros resolvem. O custo das duas arenas é alguma disputa entre threads, que não apareceu nas medições.

**O que fica em aberto.** O efeito ao longo de horas de uso não foi medido.

## O que não baixa por aqui

O app recém-aberto continua em cerca de 330 MB somando os processos: 220 a 240 MB da tela e uns 100 MB do
app com o daemon. Só uma janela vazia do WebKitGTK já passa de 190 MB, então a meta de 150 MB exigiria trocar o
motor da interface. Quem precisa de menos roda só o daemon (`av daemon`) e usa a CLI.

## Medir de novo

1. Use uma instância isolada ([desenvolvimento](desenvolvimento.md)), com os mesmos dados nas duas versões. Com o
   daemon em outra pasta ou porta, o app pode abrir vazio, e a comparação perde o sentido.
2. Espere a tela assentar e deixe uma sessão ativa no **Ao vivo**: sem bolinha pulsando, as duas versões empatam.
3. Some todos os processos (app, `WebKitWebProcess` e `WebKitNetworkProcess`) e faça várias rodadas alternadas.
   Para a CPU, `pidstat -p <pid> 5`; para a memória, o `Pss` de `/proc/<pid>/smaps_rollup`, que não conta duas
   vezes o que é compartilhado.
