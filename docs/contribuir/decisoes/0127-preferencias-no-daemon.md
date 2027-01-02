# 0127. As preferências da interface moram no daemon, com uma cópia em cada janela

- **Status:** aceita
- **Data:** 2027-01-01
- **Complementa:** [0065](0065-escolha-de-execucao.md), que já tinha levado os padrões de execução para o daemon

## Contexto

As preferências ficavam no `localStorage` (`av.settings`), e a foto de fundo, no IndexedDB. Isso causava quatro problemas:

- o app instalado e o navegador (`pnpm dev`) são endereços diferentes, e cada um tinha as suas;
- cada janela regravava o objeto inteiro a partir da própria memória, e a última desfazia a mudança da outra;
- uma versão mais antiga do app apagava os campos que não conhecia;
- a falha ao gravar passava em silêncio.

O app precisa abrir e funcionar com o daemon parado. Quem garante isso é a cópia local, e não o lugar onde mora o original.

## Decisão

1. **O daemon guarda o original**: as preferências na tabela `settings` (chave `app_settings`) e a foto em `<dados>/app-wallpaper`. Ele
   **não conhece os campos nem valida os valores**, que continuam sendo do app. Assim, app e daemon de versões diferentes não apagam campo um do
   outro.
2. **Cada pedido leva só os campos mudados** (`PUT /api/app-settings`), e o daemon os junta com uma trava. Duas janelas mudando campos
   diferentes ficam com as duas mudanças; no mesmo campo, vale a última que chegou.
3. **Cada janela tem uma cópia** em `av.settings`. Ela serve à primeira pintura e ao uso com o daemon parado.
4. **Uma mudança vale na hora e entra numa fila** (`av.settings.pending.<id>`), que só esvazia quando o daemon confirma. Com ele parado não há
   aviso de erro: a fila vai quando a conexão volta. Enquanto houver pendente, o valor dele ganha do que vier do daemon. Se o
   daemon atende e não consegue gravar, a janela avisa uma vez e tenta de novo sozinha, de 2 s até 1 min.
5. **O daemon avisa** (`app_settings_changed`), e as outras janelas releem. Não há consulta de tempos em tempos.
6. **A migração só completa** (`only_if_unset`): cada janela manda, uma vez, o que tem de diferente do padrão, e nada passa por cima do que já
   existe. O texto antigo fica em `av.settings.before-file`, e a foto antiga continua no IndexedDB.
7. **Banco novo ou refeito:** se o daemon diz que não tinha nada (`saved: false`) e a janela já migrou, ela manda a cópia inteira antes de
   aplicar qualquer resposta.
8. **Um valor recusado não prende os outros.** Na gravação e na migração, a recusa faz a janela mandar um campo por vez e largar só o que não
   passa.

### O que fica em cada janela

`LOCAL_KEYS` (`app/src/lib/user-settings.ts`): larguras e abertura dos painéis da conversa e a GPU do terminal. Duas abas do mesmo endereço
dividem o `localStorage`, mas uma não muda esses campos na outra: eles só valem na abertura seguinte. Campo novo nasce compartilhado.

O lugar dos ícones das faixas (`stripePlaces`) é compartilhado; o que está aberto, não. Quando outra janela move um ícone, o que estava aberto
aqui acompanha, inclusive uma tela de plugin. Se o lado novo já está ocupado, fica o que estava nele.

## Alternativas descartadas

- **Um arquivo gravado por quem serve a interface** (o shell do Tauri e o servidor do Vite): chegou a ser implementado e saiu antes de ir para
  uma versão. Sincronizava também com o daemon parado, mas custava dois gravadores com as mesmas regras, em Rust e em Node, uma trava própria entre
  eles, cópia e recuperação de arquivo corrompido. A cópia local e a fila eram necessárias do mesmo jeito.
- **Só o Tauri grava:** o navegador continuaria separado.
- **Exportar e importar à mão:** não evita que uma janela desfaça a outra.

## Consequências

- **Com o daemon parado, uma mudança só chega às outras janelas quando ele volta.** Trocar ou remover a foto pede o daemon.
- **Com o daemon parado e o armazenamento do navegador apagado**, o app abre nos padrões até ele subir.
- **Quem usa o mesmo daemon divide as preferências**, inclusive um `pnpm dev` de outra pasta ou porta. Para testar sem mexer nas suas, use a
  [instância isolada](../desenvolvimento.md#instância-isolada-usar-o-agent-vision-para-desenvolver-nele).
- Um valor fora do padrão vindo de uma segunda janela passa a valer onde a primeira usava o padrão: não dá para saber se o padrão foi escolhido.
- Um pendente antigo ganha de uma mudança mais nova feita em outra janela enquanto esta estava sem o daemon.
- O mesmo campo mudado em duas janelas quase juntas perde uma das mudanças, inclusive dentro de um objeto, como dois atalhos no `keymap`.
- Uma versão anterior do app ignora o que está no daemon e usa o `localStorage` dela. Um daemon sem a rota conta como parado.
