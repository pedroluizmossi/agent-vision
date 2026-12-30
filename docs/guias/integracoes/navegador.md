# Navegador

O plugin **Navegador**, que vem com o app, abre páginas para você e para os agents. Você acompanha e mexe na mesma aba que o agent
usa.

## Abrir uma página

Clique em **Navegador** na lateral ou na faixa de ferramentas (dá para [pôr no menu do topo](../plugins.md#integrar-uma-tela-ao-app)) e digite um endereço. Sem `http://` ou `https://`, vale `https://`, ou
`http://` num endereço desta máquina (`localhost:3000`). Você também pode pedir a um agent: "abra localhost:3000 e confira o
formulário de login". A conversa mostra um cartão com a página, e **Abrir no painel lateral** leva até ela.

O botão ao lado do endereço cita a página no rascunho da conversa, e você decide se manda.

## Onde a página abre

| Onde você está | O que aparece |
| --- | --- |
| App desktop | A página de verdade, dentro da janela. Os agents usam essas mesmas abas. |
| Interface no navegador, ou app fechado | Um Chrome sem janela, que o daemon abre quando um agent ou você pede uma página. O painel mostra imagens dele. |

No app desktop, uma página sai da frente enquanto um menu ou diálogo do app passa por cima dela. Para usar sempre o Chrome sem janela,
desligue **Navegador dentro da janela** em **Configurações → Conversa**.

O Chrome sem janela precisa do Chrome, Chromium, Edge ou Brave instalado. Em **Configurações → Plugins → Navegador**:

| Opção | Efeito |
| --- | --- |
| **URL CDP externa** | Usa um Chrome que você já abriu com `--remote-debugging-port`. Os agents passam a usar só ele, e o daemon não o encerra. No app desktop, desligue também **Navegador dentro da janela** para vê-lo no painel. |
| **Caminho do navegador** | O executável, quando ele não está num lugar conhecido. Um caminho que não existe é um erro. |
| **Modo headless** | Desligado, o Chrome abre com janela própria. |

O daemon encerra o Chrome que ele abriu depois de 10 minutos sem nenhum pedido ao plugin, com janela própria ou não. Com o painel
aberto isso não acontece. As abas se perdem, e os logins ficam no perfil.

## O que os agents podem fazer

As tarefas sem preset já recebem as ferramentas. Num preset, marque **Navegador** em **Ferramentas de plugins**. Para tirá-las das
tarefas sem preset, desligue a opção nas extensões do plugin.

- **Ler:** `browser__tabs`, `browser__read_page` (o texto e os elementos clicáveis, `e1`, `e2`...) e `browser__screenshot`. São as
  únicas que uma tarefa só leitura recebe.
- **Agir:** `browser__navigate`, `browser__tab_new`, `browser__tab_close`, `browser__click`, `browser__type`, `browser__press`,
  `browser__scroll` e `browser__eval`, que roda JavaScript na página.

**O navegador e a aba ativa são um só, para você e para todas as tarefas.** Duas tarefas navegando ao mesmo tempo disputam a aba.

Um `confirm` ou `alert` que a página abre durante um gesto do agent é cancelado, e o texto vai para o agent. No painel do Chrome sem
janela, o diálogo que o seu clique abre também é cancelado, e o texto aparece no painel. A captura que não cabe no limite de um
resultado sai em JPEG. Um script de `browser__eval` tem 10 segundos e devolve até 200 KiB.

## Seus logins

O perfil é separado do seu navegador e do próprio app, e guarda os logins entre uma abertura e outra. **Um agent age com os logins que
você fizer ali.** O valor de um campo de senha não aparece em `browser__read_page`, mas `browser__eval` pode ler a página inteira.
Veja o que isola as páginas em [Segurança](../../conceitos/seguranca.md#navegador) e onde ficam os arquivos em
[Armazenamento](../../conceitos/armazenamento.md).
