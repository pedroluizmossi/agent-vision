# Navegador

O plugin **Navegador**, que vem com o app, abre páginas para você e para os agents. Cada tarefa trabalha na própria aba, e você pode
acompanhar e mexer em qualquer uma.

## Abrir uma página

Clique em **Navegador** na faixa de ferramentas (dá para [pôr no menu do topo](../plugins.md#integrar-uma-tela-ao-app)) e digite um endereço. Sem `http://` ou `https://`, vale `https://`, ou
`http://` num endereço desta máquina (`localhost:3000`). Você também pode pedir a um agent: "abra localhost:3000 e confira o
formulário de login". A conversa mostra uma linha com a página, e **Abrir** leva até ela.

O que não é um endereço vira uma busca, no buscador escolhido em **Configurações → Ferramentas → Navegador → Buscador do navegador**. Enquanto você
digita, a barra sugere os serviços no ar e as páginas já visitadas. Uma aba nova mostra os mesmos serviços e as páginas recentes.

O histórico fica só neste computador, e os agents não o veem. Apague-o em **Limpar**, na aba nova, ou desligue **Guardar histórico** em
**Configurações → Plugins → Navegador**.

Parada, a barra de endereço destaca o site. Clique nela para ver e editar o endereço completo.

**Mais → Citar esta página na conversa** põe a página no rascunho, e você decide se manda.

## Abrir os links do app aqui

No app desktop, os links da conversa, dos PRs e dos itens, e as portas dos serviços, abrem numa aba sua do Navegador, e o painel aparece. Se
você já tem uma aba nesse endereço, ela volta à frente. A confirmação dos links escritos por um agent continua.

- **Ctrl + clique** abre no navegador do sistema. Na confirmação de um link da conversa, **Abrir fora do app** faz o mesmo.
- Em **Configurações → Ferramentas → Navegador**, **Abrir links no Navegador** aceita **Todos**, **Só desta máquina** (as portas dos
  serviços e outros endereços `localhost`) ou **Nenhum**. Com **Nenhum**, é o **Ctrl + clique** que abre aqui.

Na primeira vez num site, entre na sua conta: os [logins são separados](#seus-logins) dos do seu navegador. Vão sempre para o navegador do
sistema os links clicados dentro de um diálogo aberto, e todos eles com **Navegador dentro da janela** ou o plugin desligado, ou com o
daemon fora do ar. Na interface no navegador, um link abre uma aba comum.

## Organizar as abas

As suas abas vêm primeiro, e as dos agents depois. Quando não cabem, elas encolhem até o ícone do site.

| Para | Faça |
| --- | --- |
| Mudar a ordem | Arraste a aba, ou use **Mover** no menu do botão direito. Cada uma anda dentro do próprio grupo: fixadas, suas ou de uma tarefa. |
| Fechar | Clique no **×** ou use o botão do meio do mouse. O menu do botão direito fecha as outras ou as que vêm depois. |
| Fixar | Botão direito → **Fixar aba**. Ela vai para o começo e não fecha por engano. |
| Reabrir a última fechada | Botão direito em qualquer aba → **Reabrir aba fechada**. |
| Achar uma aba | Clique no número no fim da faixa e digite o nome. |

Para pôr as abas numa coluna ao lado da página, com um grupo por tarefa, use **Mais → Abas na lateral**. O botão no alto da coluna deixa só
os ícones, e com o painel estreito isso acontece sozinho. A escolha também fica em **Configurações → Ferramentas → Navegador**, em
**Abas do navegador**.

A ordem, as fixadas e a lista das fechadas valem até você fechar o app.

## Mostrar ao agent o que mudar

1. Clique em **Apontar um elemento**, ao lado do endereço, e depois no elemento da página. **Esc** cancela.
2. Escreva o que mudar e clique em **Pôr na mensagem**.

O rascunho da conversa aberta recebe o seu comentário, o recorte da tela, o seletor e o começo do HTML do elemento. Nada é enviado sem
você mandar. Um elemento dentro de um quadro (`iframe`) de outro site é apontado como o quadro inteiro.

## Testar em outros tamanhos de tela

O botão **Tamanho de tela** põe a aba no tamanho de um celular (390 × 844), tablet (820 × 1180) ou desktop (1440 × 900). Se não couber no
painel, a página aparece encolhida. Só o tamanho muda: a página continua vendo um navegador de computador, sem toque.

## Onde a página abre

| Onde você está | O que aparece |
| --- | --- |
| App desktop | A página de verdade, dentro da janela. Os agents usam essas mesmas abas. |
| Interface no navegador, ou app fechado | Um Chrome sem janela, que o daemon abre quando um agent ou você pede uma página. O painel mostra imagens dele. |

No app desktop, uma página sai da frente enquanto um menu ou diálogo do app passa por cima dela. Para usar sempre o Chrome sem janela,
desligue **Navegador dentro da janela** em **Configurações → Ferramentas → Navegador**.

O Chrome sem janela precisa do Chrome, Chromium, Edge ou Brave instalado. Em **Configurações → Plugins → Navegador**:

| Opção | Efeito |
| --- | --- |
| **URL CDP externa** | Usa um Chrome que você já abriu com `--remote-debugging-port`. Os agents passam a usar só ele, e o daemon não o encerra. No app desktop, desligue também **Navegador dentro da janela** para vê-lo no painel. |
| **Caminho do navegador** | O executável, quando ele não está num lugar conhecido. Um caminho que não existe é um erro. |
| **Modo headless** | Desligado, o Chrome abre com janela própria. |
| **Guardar histórico** | Desligado, as páginas abertas não são guardadas nem sugeridas. |
| **Mostrar o que o agent faz** | Desligado, o [ponteiro do agent](#acompanhar-o-agent) não aparece. |

O daemon encerra o Chrome que ele abriu depois de 10 minutos sem nenhum pedido ao plugin, com janela própria ou não. Com o painel
aberto isso não acontece. As abas se perdem, e os logins ficam no perfil.

## O que os agents podem fazer

As tarefas sem preset já recebem as ferramentas. Num preset, marque **Navegador** em **Ferramentas de plugins**. Para tirá-las das
tarefas sem preset, desligue a opção nas extensões do plugin.

**Ler** (as únicas que uma tarefa só leitura recebe):

| Ferramenta | O que faz |
| --- | --- |
| `browser__tabs` | Lista as abas. |
| `browser__read_page` | O texto e os elementos clicáveis (`e1`, `e2`...), por partes. Com `query`, busca na página. Entra nos quadros (`iframe`) da mesma origem; um de outro site é só citado. |
| `browser__screenshot` | Uma imagem da tela, ou só de um elemento com `ref` ou `selector`. |
| `browser__wait` | Espera um texto aparecer ou sumir, um elemento, um endereço ou a rede parar. Até 30 segundos. |
| `browser__console`, `browser__network` | Mensagens e erros de JavaScript; requisições, com status e erro. |
| `browser__request` | Cabeçalhos e corpo de uma requisição. O que parece credencial sai mascarado. |
| `browser__inspect` | Tamanho, estilos e regras CSS de um elemento, e o que o cobre. |
| `browser__measure` | Tempos de carregamento, o que mais pesa e os problemas de acessibilidade mais comuns. Não substitui uma auditoria. |

**Agir:**

| Ferramenta | O que faz |
| --- | --- |
| `browser__navigate`, `browser__tab_new`, `browser__tab_select`, `browser__tab_close` | Abre páginas e cuida das abas. |
| `browser__click`, `browser__type`, `browser__press`, `browser__scroll` | Clica (também duplo e com o botão direito), digita, aperta teclas e atalhos (`Control+K`, `Shift+Tab`) e rola. Com `clear`, `browser__type` troca o que o campo tinha. |
| `browser__hover`, `browser__drag`, `browser__select` | Passa o mouse, arrasta e escolhe num `<select>`. |
| `browser__upload` | Põe num campo um arquivo **da pasta da tarefa**, até 5 MB. |
| `browser__answer_dialog` | Combina a resposta do próximo `confirm` ou `prompt`. |
| `browser__resize`, `browser__simulate` | Muda o tamanho de tela; simula rede lenta ou sem conexão, tema escuro, toque e uma API que responde com erro. |
| `browser__record` | Grava a aba em GIF, até 2 minutos. |
| `browser__eval` | Roda JavaScript na página. |

O que `browser__simulate` liga vale só naquela aba, até o agent desfazer ou o plugin parar, 10 minutos depois do último pedido.

O console e a rede contam a partir do primeiro comando do agent na aba. O console de antes ainda aparece; as requisições, não.

### Uma aba por tarefa

O primeiro `browser__navigate` de uma tarefa abre uma aba para ela, atrás da que você está vendo. Um ponto no ícone marca a aba, na cor
da CLI enquanto o agent trabalha, e o nome da tarefa aparece ao passar o mouse. Duas tarefas não disputam mais a mesma página, mas dividem os logins, e o navegador executa um comando
por vez.

- **Sem aba própria**, as ferramentas usam a que você está vendo, a não ser que ela seja de outra tarefa: aí o agent só pode lê-la.
- **Uma aba que você citou ou apontou** passa a ser a da tarefa com `browser__tab_select`.
- **As abas abertas por agents têm um teto de 12.** A mais antiga fecha para dar lugar à nova. As suas nunca fecham sozinhas.
- **Sem tarefa**, como numa sessão do terminal, o agent usa a aba que você está vendo.

## Acompanhar o agent

Enquanto a tarefa roda, um halo pulsa em volta da página, na cor da CLI, e a barra de endereço diz qual agent está ali, com o botão
**Parar**. Passe o mouse no aviso para ver a tarefa. Com a tarefa parada, o aviso continua, e o halo some. Para não ver nenhum dos dois, desligue **Mostrar o agent trabalhando no
navegador** em **Configurações → Ferramentas → Navegador**.

Com a aba do agent à vista, um ponteiro azul anda até onde ele clica, pulsa no clique e destaca o campo em que ele digita. Entre uma ação
e outra ele espera onde parou, também numa página nova, e some depois de 45 segundos sem ações. O desenho não sai nas capturas do agent.

O agent não usa o seu mouse nem o seu teclado: os comandos dele vão direto para a página, e você pode continuar digitando em outro campo ou
em outra janela. A página, porém, é uma só. Com o seu mouse sobre ela, os dois mexem no mesmo lugar, e um menu que o agent abriu pode
fechar.

Quando o agent da conversa aberta abre uma página, o painel vai para a aba dele. Para ficar onde está, desligue **Acompanhar o agent no
navegador** em **Configurações → Ferramentas → Navegador**.

## Gravar em GIF

1. Clique em **Mais → Gravar esta aba em GIF**.
2. Use a página, ou deixe o agent usar, e clique em **Parar a gravação**. O limite é de 2 minutos.
3. Escolha **Pôr na mensagem** para anexar à conversa aberta, ou salve o arquivo. Se a conversa não puder receber arquivos, o aviso diz isso e a
   gravação continua ali para salvar.

O ponteiro do agent aparece na gravação. O agent também grava, se você pedir, e recebe o caminho do arquivo. As 20 últimas gravações ficam
neste computador.

## DevTools

**Mais → Abrir as DevTools** abre as ferramentas do Chromium para a aba, numa janela própria. Só no app desktop. O agent continua
trabalhando com elas abertas.

## Limites

Um `confirm` ou `alert` que a página abre durante um gesto do agent é cancelado, a não ser que ele tenha combinado a resposta antes. O texto vai para o agent. No painel do Chrome sem
janela, o diálogo que o seu clique abre também é cancelado, e o texto aparece no painel. A captura que não cabe no limite de um
resultado sai em JPEG. Um script de `browser__eval` tem 10 segundos e devolve até 200 KiB.

## Seus logins

O perfil é separado do seu navegador e do próprio app, e guarda os logins entre uma abertura e outra. **Um agent age com os logins que
você fizer ali.** O valor de um campo de senha não aparece em `browser__read_page`, mas `browser__eval` pode ler a página inteira.
Veja o que isola as páginas em [Segurança](../../conceitos/seguranca.md#navegador) e onde ficam os arquivos em
[Armazenamento](../../conceitos/armazenamento.md).
