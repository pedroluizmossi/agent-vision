# Pacotes visuais do Mundo

Como criar um visual novo para o [Mundo](../guias/app/ao-vivo.md#mundo), do Ao vivo. Um pacote é uma pasta com artes e um
`skin.json`, sem código. O app acha a pasta sozinho e a oferece nas opções.

Para publicar sem esperar uma versão do app, ponha o pacote na [Loja](../guias/app/loja.md): o `skin.json` é o mesmo, com as regras do
[formato da loja](https://github.com/pedroluizmossi/agent-vision-store/blob/main/docs/formato.md). Um mascote da loja é um arquivo só dele, com
uma folha de gestos, e não precisa dos passos de [Criar um mascote](#criar-um-mascote).

## Quem cuida de quê

| Parte | O que decide | Onde fica |
| --- | --- | --- |
| Mundo | que terrenos existem, quem está em cada um e o que faz | `app/src/lib/live-world.ts` |
| Palco | posição, arrastar, zoom, clique, placas e textos | `app/src/components/live-wall/world/` |
| Pacote | a cara | `app/src/skins/<nome>/` |

O palco tem um arquivo por assunto: `LiveWorld.tsx` arruma, arrasta e enquadra; `Plot.tsx` monta o terreno de uma equipe, com
`Actor.tsx` (mascote), `Boat.tsx` (barco) e `Talk.tsx` (quem pediu a quem e a mensagem); `Sign.tsx` é a placa, com a resposta;
`Home.tsx`, `Water.tsx` e `Beam.tsx` são a casa, o mar e a luz do farol. Os terrenos recebem do Mundo a equipe e a última mensagem
prontas. O que o agent faz agora vem das mesmas consultas dos cartões do Canvas.

O palco não conhece nenhum pacote pelo nome. Se um visual pedir um `if` no palco, o que falta é um campo no `skin.json`.

## Criar um pacote

1. Crie `app/src/skins/<nome>/`, com letras minúsculas, números e hífens.
2. Comece com um `skin.json` que empresta tudo da ilha e troca uma peça:

   ```json
   {
     "name": { "en": "Desert", "pt": "Deserto" },
     "base": "island",
     "sea": ["#e9c98f", "#3a2c3f"],
     "pieces": {
       "house": { "art": "casa.png", "size": [40, 40] }
     }
   }
   ```

3. Em `app/`, rode `pnpm dev` e abra `http://localhost:1420/skins.html`. A página mostra as peças, os lugares de cada terreno
   e todos os gestos, de dia e de noite.
4. Troque as outras peças aos poucos. O que faltar continua vindo da `base`.
5. Rode `pnpm vitest run src/lib/skins.test.ts`. O teste aponta peça que falta, arte com medida diferente da do manifesto e
   lugar fora do terreno.

## O `skin.json`

As medidas são em pontos da arte, a partir do canto de cima à esquerda. O tipo completo é `SkinSpec`, em `app/src/lib/skins.ts`.

| Campo | O que é |
| --- | --- |
| `name` | o nome em inglês e em português |
| `base` | o pacote que empresta o que falta neste |
| `scale` | pixels de tela por ponto da arte; na pixel art, um número inteiro |
| `density` | pontos do arquivo por ponto da arte. Com 2, o PNG tem o dobro do tamanho em cada lado, com cada ponto repetido, e a pixel art encolhe no zoom sem ficar com pixels desiguais |
| `pixelated` | amplia sem suavizar; para pixel art sem `density` |
| `sea`, `trail` | a cor do fundo e a das trilhas: `[dia, noite]` |
| `water` | o ladrilho do mar (`art`, `night`, `size`), que se repete embaixo de tudo e anda com o mapa. As bordas opostas precisam emendar. Sem ele, o mar é a cor de `sea` |
| `night` | o filtro CSS que escurece as artes sem versão noturna |
| `home` | o terreno do usuário, com os lugares de `house`, `mill` e `tower` |
| `terrains` | os terrenos das equipes, do menor para o maior |
| `pieces` | `house`, `tower`, `mill`, `cloud`, `flag`, `crates`, `tent`, `boat` e `mail` |
| `mascots` | os mascotes do pacote; o que faltar é o do companheiro, em SVG |

Toda arte é um SVG ou PNG da pasta e aceita:

- **`size`**: largura e altura de um quadro.
- **`foot`**: o ponto que encosta no chão. O padrão é o meio da base.
- **`frames`** e **`seconds`**: os quadros, lado a lado na horizontal, e quanto dura uma volta. Não anime dentro do SVG: o app não
  conseguiria parar a animação em **Reduzir animações**.
- **`night`**: a arte do modo escuro, para o que tem luz própria.

Um terreno tem também **`spots`**, onde os mascotes pisam (o app usa o menor terreno em que a equipe cabe), e **`places`**: `corner`
(caixas ou barraca), `sky` (chuva), `dock` (barco), `mail` (envelope) e `flag` (bandeira). **`lands`** traz a mesma ilha em outras terras,
cada uma com `art` e, se quiser, `night`, na medida e com os lugares da comum. O app dá uma terra a cada projeto, na ordem do manifesto,
e o pacote escolhe quantas e quais. O farol tem **`light`**, de onde sai a
luz, e o barco, **`seats`**.

## Mascotes

Sem `mascots`, o pacote usa os mascotes do companheiro, em SVG. Os próprios vêm em `art`, com um arquivo para cada mascote
(`"cat": "mascot-cat.png"`): dá para trazer só alguns. Cada arquivo tem os gestos em fila, na ordem de `moods`, com os quadros de
cada gesto juntos. O gesto que o arquivo não traz usa o desenho do companheiro.

Na imagem, a cor da CLI é a de **Um por CLI**: com um mascote fixo para todas, quem diz qual é a CLI é o texto que aparece ao
passar o mouse. O mesmo vale para o mascote trocado em **Mascote de cada CLI**.

### Criar um mascote

Um mascote novo aparece nos dois visuais, então são dois desenhos. Os gestos já existem: você desenha só o corpo.

1. Em `app/src/lib/user-settings.ts`, ponha o id em `MASCOTS`. O typecheck passa a apontar o que falta.
2. Em `app/src/components/companion/mascots.tsx`, desenhe o corpo em SVG e diga os encaixes. O desenho ocupa de 0 a 64 na largura, com
   os pés perto de 82 na altura:

   | Campo | O que é |
   | --- | --- |
   | `back`, `front` | o que fica atrás e na frente dos braços |
   | `eyes`, `mouth` | o centro de cada olho e da boca; `mouth` é `null` se o desenho já tem uma, como o bico da coruja |
   | `shoulders` | de onde saem os braços |
   | `limb` | a cor e a grossura do braço, e a cor da mão |

   Pinte um enfeite com `var(--brand)`: é a cor da CLI. Confira se ele não some no pelo com as quatro cores.
3. Em `app/src/locales/foundation.ts`, dê o nome dele em inglês e em português, em `settings.companion.<id>`.
4. Abra `http://localhost:1420/skins.html` e olhe os doze gestos, de dia e de noite. Braço solto ou boca fora do lugar é encaixe errado.
5. Para a Pixel art, o corpo é um modelo no gerador do Parkoon. Sem ele, o app mostra ali o desenho em SVG, e nada quebra.
6. Gere o ícone do app dele com `UPDATE_APP_ICONS=1 pnpm vitest run src/app-icon.test.tsx`.
7. Atualize a lista de mascotes no [guia da tarefa](../guias/app/tarefa.md#companheiro-no-campo) e nas
   [configurações do app](../referencia/configuracoes-do-app.md), e rode `pnpm vitest run src/lib/companion.test.ts src/lib/skins.test.ts`.

Para ele representar uma CLI por padrão, mude `CLI_MASCOT`, em `app/src/lib/companion.ts`.

## De onde vem a Ilha

Todos os SVG de `app/src/skins/island/` são desenhados por `app/scripts/ilha.mjs`. Não edite o SVG à mão: o teste
`scripts/ilha.test.mjs` compara cada um com o que o gerador desenha.

1. Mude o desenho em `app/scripts/ilha.mjs`. As cores de cada terra ficam em `LANDS`, e o contorno das ilhas em `GROUNDS` e `coast`.
2. Em `app/`, rode `node scripts/ilha.mjs`. Ele grava só o que mudou; com `--check`, só diz o que está diferente.
3. Confira na página de amostra e commite os SVG junto.

O `skin.json` da Ilha é escrito à mão, e o gerador lê dele as medidas e os lugares, para não pôr uma flor onde alguém pisa.

## De onde vem o Pixel art

As imagens de `app/src/skins/pixel/` são modelos 3D pequenos, montados em código e transformados em sprites pelo motor do Parkoon,
um jogo do mesmo autor. O gerador fica no repositório dele, que é privado, e grava os PNGs e o `skin.json` prontos
(`cargo run --release -p engine --example skins -- <pasta>`). O agent-vision só guarda o resultado: para mudar uma peça sem o gerador,
edite o PNG ou troque a arte no `skin.json`.
