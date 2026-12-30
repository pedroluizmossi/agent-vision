---
id: loja
title: Loja
title_en: Store
category: automation
order: 15
icon: Store
keywords: [loja, store, tema, temas, visual, mascote, pacote, instalar, marketplace, themes, mascots]
routes: ["/store"]
---

# Loja

A **Loja** (`#/store`, no cabeçalho) muda a cara do agent-vision sem esperar uma versão nova do app. Ela tem três tipos de pacote:

| Tipo | O que muda | Onde você vê |
| --- | --- | --- |
| **Tema** | as cores do app, no modo claro e no escuro. Fontes, cantos e formas continuam como você escolheu | no app inteiro |
| **Visual do Mundo** | as ilhas, as construções, o barco e o céu | no [Mundo](ao-vivo.md#mundo), na tela Ao vivo |
| **Mascote** | o [companheiro do campo](tarefa.md#companheiro-no-campo) e os agents do Mundo | nas conversas e no Mundo |

Na mesma tela ficam os [plugins oficiais](../../referencia/extensoes.md), que já vêm com o app. Instalar um plugin não o liga: antes, você vê
as permissões dele em **Configurações → Extensões → Plugins**.

## Experimentar antes de ficar com um

1. Em **Descobrir**, clique em **Experimentar** no pacote. O app inteiro muda na hora, e uma faixa no alto diz **Nada foi instalado**.
2. Ande pelo app como sempre. Num visual do Mundo, **Ver no Mundo** leva direto até lá. Num mascote, ele aparece na própria faixa.
3. Clique em **Manter** para instalar e passar a usar, ou em **Desfazer** para voltar ao que era.

Fechar o app durante a prévia também desfaz. **Instalar**, no cartão, guarda o pacote sem pôr em uso; o aviso que aparece tem o botão
**Usar agora**. Clique na imagem do pacote para ver de perto, com o autor, a licença e o tamanho.

## O que está instalado

**Instalados** mostra o que está neste computador, com ou sem internet. **Usar** troca para o pacote, e a lixeira remove. Se ele estiver em
uso, o app volta ao padrão: o tema Carbono, o visual Ilha ou nenhum companheiro.

O que você instala aparece também junto das opções do app: os temas em **Configurações → Aparência → Tema e cor**, os visuais em **Visual do
Mundo e do companheiro** e os mascotes em **Companheiro no campo da conversa** e **Mascote de cada CLI**. Ali dá para usar um mascote numa
CLI só.

### Versões novas

Um ponto no botão da Loja, no cabeçalho, avisa que há versão nova de algo que você instalou, e **Atualizar** aparece no cartão. Em
**Configurações → Extensões → Loja**, você desliga essa procura ou liga a atualização automática.

## Quando algo não dá certo

| O que aparece | O que quer dizer |
| --- | --- |
| **A loja ainda não abriu** | esta versão do app ainda não traz a chave que confere o catálogo. Os plugins oficiais funcionam |
| **A loja não respondeu** | sem internet, ou o GitHub fora do ar. A tela mostra o último catálogo que recebeu, e o que está instalado funciona |
| **o pacote recebido não é o do catálogo** | o arquivo baixado não é o que foi publicado. Nada foi instalado; tente de novo mais tarde |
| **Pede o agent-vision 0.42.0 ou mais novo** | o pacote usa algo que a sua versão não tem. [Atualize o app](atualizar.md) |
| **A loja tirou do ar, e ele foi desligado aqui** | a versão tinha um problema, e o motivo vem junto. Você decide se remove |

## Fazer um tema com as suas cores

Em **Configurações → Aparência → Tema e cor**, **Exportar estas cores** salva um `theme.json` com as cores que você vê agora, no claro e no
escuro, já com a cor de destaque. É o arquivo de um tema da loja: o formato do pacote está no
[agent-vision-store](https://github.com/pedroluizmossi/agent-vision-store/blob/main/docs/formato.md). A conferência de lá recusa um tema em que
o texto fica difícil de ler e diz qual cor precisa mudar. A loja ainda não aceita pacotes de fora do projeto.

## Por dentro

Um pacote não executa nada: é uma lista de cores, ou imagens com medidas. O catálogo é assinado, e o daemon confere a assinatura e o conteúdo de
cada pacote antes de gravar. O pedido ao GitHub não leva nada sobre você nem sobre os seus projetos, e só sai quando você abre a Loja ou quando há
algo instalado para procurar versão nova. As decisões estão na
[ADR 0099](../../contribuir/decisoes/0099-loja-com-catalogo-assinado.md), e o endereço do catálogo muda com
[`AV_STORE_URL`](../../referencia/ambiente.md).
