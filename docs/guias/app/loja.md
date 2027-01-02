---
id: loja
title: Loja
title_en: Store
category: extensions
order: 10
icon: Store
keywords: [loja, store, coleção, coleções, kit, novidades, collections, tema, temas, visual, mascote, plugin, plugins, mcp, servidor, skill, skills, preset, workflow, pacote, instalar, marketplace, themes, mascots]
routes: ["/store"]
---

# Loja

Abra **Loja** no cabeçalho (`#/store`) para personalizar o app ou instalar uma integração.
Use a tabela para identificar o tipo de pacote e onde procurar a mudança depois da instalação.

| Tipo | O que muda | Onde você vê |
| --- | --- | --- |
| **Tema** | as cores do app, no modo claro e no escuro, e as do código e do terminal, se ele as trouxer. Fontes, cantos e formas só mudam se você aceitar o estilo que ele sugere | no app inteiro |
| **Visual do Mundo** | as ilhas, as construções, o barco e o céu | no [Mundo](ao-vivo.md#mundo), na tela Ao vivo |
| **Mascote** | o [companheiro do campo](tarefa.md#companheiro-no-campo) e os agents do Mundo | nas conversas e no Mundo |
| **Ícone do app** | o ícone do cabeçalho, da janela e da bandeja. O do menu de aplicativos não muda | no app inteiro |
| **Plugin** | acrescenta telas, ferramentas para os agents e outros recursos | depende do plugin; veja [Plugins](../plugins.md) |
| **Servidor MCP** | dá aos agents as ferramentas de um serviço, como a documentação de bibliotecas do Context7 | em [Conexões](../conexoes.md) |
| **Skill** | ensina os agents a fazer algo | na [biblioteca de skills](../conexoes.md#skills) |
| **Preset** | um agent pronto para um tipo de trabalho | em [Presets](../presets-e-modelos.md) |
| **Workflow** | uma sequência de passos com agents | em [Workflows](workflows.md) |

Os quatro primeiros só mudam a aparência e não executam nada. O plugin é um programa, e por isso tem [regras próprias](#plugins). Os quatro últimos mudam o que
os agents fazem, e você [lê antes de instalar](#servidores-mcp-skills-presets-e-workflows).

## Achar o que serve para você

**Descobrir** abre com os destaques, as coleções, o que chegou por último e, embaixo, a loja inteira. Os botões do alto deixam só um tipo, e a busca procura pelo
nome, pelo resumo, pelo autor e pelo tipo, com as palavras em qualquer ordem.

Clique na imagem de um pacote para abrir a página dele: para que serve, os prints, um exemplo do resultado, o que ele pede e o que cada versão mudou. Num
plugin, **Aparece em** diz em que lugares do app ele entra, como uma faixa na conversa ou uma página nas Configurações. **Voltar** leva para onde você estava.

A loja não mostra estrelas nem número de downloads: não há um servidor nosso para contar.

Para ver os pacotes sem o app, ou mandar o link de um para alguém, abra a [Loja no site](https://pedroluizmossi.github.io/agent-vision/loja.html). Ela lê o mesmo
catálogo, mas não instala nada.

### Coleções

Uma coleção junta pacotes que funcionam bem juntos, como o **Kit de revisão**. A página dela diz por que cada um está ali.

1. Desmarque o que você não quer. O que já está instalado fica marcado e não muda.
2. Clique em **Instalar**. A leitura mostra, de uma vez, os textos que os agents vão seguir, o que vai rodar no seu computador e os servidores.
3. Confirme. Os pacotes entram um por um, do mesmo jeito que entrariam sozinhos, e a lista seguinte tem o botão do que falta em cada um: ligar o plugin, escolher onde a
   skill vale. Dá para deixar para depois.

Se um não entrar, os outros ficam, e o botão tenta de novo só os que faltam. Uma coleção que só muda a aparência tem **Experimentar** no lugar de **Instalar**, e mostra tudo
junto no app. Se os pacotes são alternativas, como vários ícones, ela instala todos de uma vez, e você escolhe qual usar.

Depois de instalada, a coleção não prende nada: cada pacote se atualiza e se remove sozinho.

## Experimentar antes de ficar com um

1. Em **Descobrir**, clique em **Experimentar** no pacote. O app inteiro muda na hora, e uma faixa no alto diz **Nada foi instalado**.
2. Ande pelo app como sempre. Num visual do Mundo, **Ver no Mundo** leva direto até lá. Num mascote, ele aparece na própria faixa.
3. Clique em **Manter** para instalar e passar a usar, ou em **Desfazer** para voltar ao que era.

Fechar o app durante a prévia também desfaz. **Instalar**, no cartão ou na página do pacote, guarda sem pôr em uso; o aviso que aparece tem o botão
**Usar agora**.

Um plugin não tem **Experimentar**, porque isso rodaria o código dele antes de você aprovar.

## Plugins

1. Clique na imagem do plugin. **O que ele pede** mostra, antes de baixar, se ele usa a rede, que permissões quer na API, o comando que executa e o que
   precisa estar no seu computador, como o Node.js.
2. Clique em **Instalar**. Ele entra desligado, e a aprovação abre em seguida.
3. Confira e ligue. Se fechar a aprovação, ele fica instalado e desligado, e **Ligar** continua em **Instalados** e na página dele. O mesmo vale
   se a aprovação não puder ser aberta na hora: o aviso diz para olhar em **Instalados**.

Ali também aparece se ele está ligado, com **Desligar** e **Configurar**, que leva às Configurações, onde ficam as opções e os logs.

- **Atualizar** conta antes o que mudou e se ele passa a pedir algo a mais. Os dados e a configuração ficam. O plugin só pede aprovação de novo se a versão nova quiser algo a mais. No Windows, onde ele roda
  sem sandbox, cada versão pede. **Atualizar sozinho** não vale para plugins.
- **Remover** apaga também os dados que ele guardou, como as pendências do My TODO. A configuração fica, para o caso de você instalar de novo.
- Se você mudou os arquivos dele à mão, a loja avisa e não atualiza, para não apagar o que você fez.
- Até a 0.41, alguns plugins vinham dentro do app. Se você instalou um deles, não precisa reinstalar: a loja o reconhece e mostra **Atualizar** quando há
  versão nova. O app não o atualiza mais sozinho.

## Servidores MCP, skills, presets e workflows

**Instalar** abre uma leitura antes de mudar qualquer coisa: o texto inteiro que os agents vão seguir ou, num servidor, o comando que roda ou o endereço com quem
ele fala, e a chave que ele pede. Só depois o botão **Instalar** da leitura cria algo.

O que chega fica junto do que você já tem, e se edita do mesmo jeito. Nada age sozinho:

- **Servidor MCP:** entra desligado, e a conexão abre em seguida. Escolha de onde vem a chave (o [cofre](../conexoes.md#cofre) ou uma variável do daemon), clique em
  **Testar** e ligue. A loja nunca traz uma chave. Se não der para abrir a conexão na hora, o aviso diz onde ligá-la.
- **Skill:** não vale em lugar nenhum. Na própria leitura, ou depois em **Configurações → Skills**, marque **Toda tarefa** ou **Terminal**.
- **Preset:** aparece na lista e só roda quando você o escolhe. A CLI e o modelo são os do [nível](../niveis-de-modelo.md) que o trabalho pede.
- **Workflow:** entra na sua biblioteca, parado.

Se você já tem algo com o mesmo nome, o que chega ganha um número, como `context7-2`, e a leitura avisa.

### Quando sai uma versão nova

**Atualizar** conta o que mudou e mostra a diferença no texto, linha por linha. O que você editou continua seu: a leitura avisa, e só troca se você marcar **Trocar pelo da loja**. O que você apagou não
volta, a não ser que você marque **Criar de novo**. A CLI, o modelo, a chave e onde cada coisa vale ficam como você deixou.

Um servidor continua ligado se só a versão dele mudou. Se mudou o comando, o endereço ou para onde vai a chave, ou se ele ganhou uma
ferramenta ou passou a tratar outra como leitura, ele volta desligado, para você conferir.

**Remover** apaga o que está como a loja deixou, e tira dos projetos e presets que o usavam. O que você editou fica, e passa a ser só seu.

## O que está instalado

**Instalados** lista o que está neste computador, com ou sem internet. **Usar** troca para o pacote, e a lixeira remove. Se ele estiver em
uso, o app volta ao padrão: o tema Carbono, o visual Ilha, nenhum companheiro ou a coruja do agent-vision.

O que você instala aparece também junto das opções do app: os temas em **Configurações → Aparência → Tema e cor**, os visuais em **Visual do
Mundo e do companheiro** e os mascotes em **Companheiro no campo da conversa** e **Mascote de cada CLI**. Ali dá para usar um mascote numa
CLI só. Os ícones ficam em **Ícone do app**, junto dos temas. Um ícone pode vir com um tema que combina com ele: **Usar**, na Loja, põe os dois, e em
Configurações o botão **Usar também o tema** aparece ao escolher o ícone.

### Versões novas

Um ponto no botão da Loja, no cabeçalho, avisa que há versão nova de algo que você instalou, e **Atualizar** aparece em **Instalados**. Em
**Configurações → Extensões → Loja**, você desliga essa procura ou liga a atualização automática, que vale só para temas, visuais, mascotes e ícones.

## Quando algo não dá certo

| O que aparece | O que quer dizer |
| --- | --- |
| **A loja não respondeu** | sem internet, ou o GitHub fora do ar. A tela mostra o último catálogo que recebeu, e o que está instalado funciona |
| **o pacote recebido não é o do catálogo** | o arquivo baixado não é o que foi publicado. Nada foi instalado; tente de novo mais tarde |
| **Pede o agent-vision 0.42.0 ou mais novo** | o pacote usa algo que a sua versão não tem. [Atualize o app](atualizar.md) |
| **A loja tirou do ar, e ele foi desligado aqui** | a versão tinha um problema, e o motivo vem junto. Você decide se remove. Um plugin ou um servidor não liga de novo até haver uma versão corrigida, e uma skill deixa de chegar aos agents. Um preset ou workflow só recebe o aviso: ele só age quando você o escolhe |
| **o programa /usr/bin/node não existe** | o plugin precisa do Node.js do sistema. Um Node instalado por `nvm` ou parecido fica fora do alcance do sandbox |

## Fazer um tema com as suas cores

Em **Configurações → Aparência → Tema e cor**, clique em **Criar tema**. O editor começa pela aparência em uso:

1. Escolha **Claro** ou **Escuro**. Cada modo tem as suas cores.
2. Mude o **Fundo da página** e o **Botão principal** e clique em **Gerar o resto**: as outras oito cores daquele modo saem dos dois.
3. Para acertar um detalhe, clique nele na prévia ou na lista. A prévia muda na hora, e o app não.
4. Nas abas **Código** e **Terminal**, o tema pode trazer as cores dele. Sem elas, vale o padrão do app.
5. Se houver cor difícil de ler, o rodapé diz quantas, e **Arrumar contraste** clareia ou escurece só essas. Dá para salvar assim mesmo.
6. Clique em **Salvar e usar**. O tema aparece em **Seus**, em todas as janelas. Para mudá-lo ou removê-lo, clique em **Editar**.

`Ctrl+Z` e `Ctrl+Shift+Z` desfazem e refazem no editor. [Veja como ele é](../../imagens/loja/editor-de-tema.png).

Dá para guardar até 20 temas. **Exportar esta aparência** salva um `theme.json`, e **Abrir um arquivo de tema** traz um para o editor, feito aqui ou por outra
pessoa. É também o arquivo de um tema da loja: o formato do pacote está no
[agent-vision-store](https://github.com/pedroluizmossi/agent-vision-store/blob/main/docs/formato.md). A conferência de lá recusa um tema em que
o texto fica difícil de ler e diz qual cor precisa mudar. A loja ainda não aceita pacotes de fora do projeto.

## Por dentro

Um pacote de aparência não executa nada: é uma lista de cores, ou imagens com medidas. Um plugin roda isolado, e só depois da sua aprovação. Uma skill, um preset ou um workflow é
texto, e a loja recusa um que tenha caractere invisível. Um servidor MCP só entra com endereço `https` ou com a versão exata do programa. O catálogo é assinado, e o daemon confere a assinatura e o conteúdo de
cada pacote antes de gravar. O pedido ao GitHub não leva nada sobre você nem sobre os seus projetos, e só sai quando você abre a Loja ou quando há
algo instalado para procurar versão nova. As decisões estão na
[ADR 0099](../../contribuir/decisoes/0099-loja-com-catalogo-assinado.md), para plugins, na
[ADR 0100](../../contribuir/decisoes/0100-plugins-pela-loja.md), para o que vira algo seu, na
[ADR 0101](../../contribuir/decisoes/0101-a-loja-entrega-e-o-dono-guarda.md) e, para as páginas e coleções, na
[ADR 0102](../../contribuir/decisoes/0102-a-vitrine-fica-fora-do-pacote.md). O endereço do catálogo muda com
[`AV_STORE_URL`](../../referencia/ambiente.md).
