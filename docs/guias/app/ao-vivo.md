---
id: ao-vivo
title: Ao vivo
title_en: Live
category: monitoring
order: 10
icon: Radio
routes: ["/live"]
---

# Mural ao vivo

Abra **Ao vivo** no cabeçalho (`#/live`) para acompanhar tarefas, conversas, sessões de terminal
e serviços. Comece por [Precisa de você](#precisa-de-você) para encontrar pendências.
O mural se atualiza automaticamente.

A tela tem três formas, e o app lembra a última (`av.live.layout`):

- **Canvas** (padrão): um desenho sem bordas, com você no topo e cada equipe embaixo de quem delegou;
- **Mundo**: a mesma coisa como um arquipélago, com um mascote no lugar de cada agent;
- **Lista**: o mesmo conteúdo em linhas, melhor em janela estreita e para usar só o teclado.

O seletor de espaço ou projeto do cabeçalho vale aqui também.

## Precisa de você

Vem antes de tudo: perguntas, pedidos de permissão e entregas retidas. **Responder** abre as opções ali mesmo, sem sair da
tela. No Canvas, clicar no nome do agent leva a vista até o cartão dele. O **X** dispensa o aviso, como na caixa
**Aguardando você** do cabeçalho.

Uma pergunta de um turno que já acabou fica aqui por 24 horas; depois, continua só na caixa do cabeçalho. A pergunta que uma
subtarefa faz a quem a delegou não aparece, porque quem responde é esse agent.

## Canvas

- Arraste o fundo para andar e use a roda do mouse para o zoom. O botão de enquadrar mostra tudo, e o minimapa diz onde você
  está.
- Arraste um cartão para mudá-lo de lugar: a equipe dele vai junto. Cada [arranjo](#exibição-e-vistas) guarda as
  próprias posições, e **Arrumar** devolve todos ao lugar.
- Clique num cartão para abrir a [conversa ao lado](#conversa-ao-lado). O ícone no canto do cartão abre a tarefa ou a sessão, e o botão
  direito traz as ações da tarefa.
- A cor da faixa e da borda do cartão diz o estado, a mesma do ponto no canto dele, a não ser que você escolha outra em
  [Exibição](#exibição-e-vistas):

  | Cor | Estado |
  | --- | --- |
  | Azul | rodando |
  | Azul-petróleo | aguardando subtarefas; com a borda inteira nessa cor, o agent espera por você ou está **parado** sem dar sinal, e isso vence o estado |
  | Cinza | na fila |
  | Magenta | entrega retida |
  | Cor de destaque do tema | para revisar |
  | Verde | concluída |
  | Vermelho | falhou |
  | Âmbar | cancelada |
  | Neutra, apagada | você, o resumo dos terminados, e a sessão do terminal ou o subagente sem atividade |

  Quem já terminou fica mais apagado do que quem trabalha. Sessão ou subagente com atividade usa a cor de rodando.
- A linha tracejada entre dois cartões, sem cor, são as mensagens trocadas fora da delegação, também entre equipes diferentes: por
  exemplo, o Assistente que escreveu a uma conversa sua. Ela mostra quantas foram, e a seta aponta para quem recebeu. Só aparece com os dois
  cartões na tela, e desvia dos outros. Clique nela para abrir a conversa de quem recebeu a última.
- Os cartões e as linhas são os mesmos do [Fluxo](comunicacao.md#fluxo) da aba Comunicação: pedido, atividade, código,
  revisão, tempo e custo. Lá, a cor é a de cada participante.

### Chat no cartão

O balão no canto de baixo do cartão abre a conversa ali mesmo, com o histórico, as ferramentas, as imagens e o campo de mensagem.
O **X**, no mesmo cartão, fecha. Você pode deixar várias abertas: todas recebem o texto ao mesmo tempo, em qualquer zoom.

- **Abrir todos** abre as conversas em andamento ou na fila e enquadra o desenho, ao lado do que espera por você se houver largura. As que já terminaram ficam fechadas; abra-as uma a
  uma. **Fechar todos** fecha tudo.
- O chat abre em qualquer [arranjo](#exibição-e-vistas), com o mesmo tamanho, e os cartões em volta abrem espaço. Em **Para baixo** e **Para o lado**, as
  linhas contornam os chats abertos, também depois de você arrastar ou mudar o tamanho de um cartão.
- Arraste a alça no canto do cartão para mudar o tamanho, ou use as setas com o foco nela. O mínimo é 320 × 320 e o duplo clique
  volta a 360 × 520. Os cartões em volta abrem espaço. Um cartão que você arrastou fica onde você o pôs em relação ao lugar dele, e pode
  ficar por baixo de um chat aberto ao lado; **Arrumar** resolve.
- O cabeçalho do cartão já tem o nome e o link da conversa. Embaixo dele aparecem só o custo, o motivo da espera e **Cancelar tudo**,
  quando houver. As outras ações, como **Virar tarefa**, estão no botão direito do cabeçalho.
- Solte um arquivo em qualquer ponto do chat: ele vai para o campo daquela conversa.
- O cartão com o chat aberto continua no Canvas quando o turno acaba, em qualquer vista, até você fechar o chat ou sair da tela.
- Mandar uma mensagem a quem já terminou tira o cartão de **Terminou agora**. O cartão em uso fica parado na tela, e o resto se arruma em volta.
- Dentro do chat, a roda do mouse rola a conversa e arrastar seleciona o texto. Para mover o cartão, arraste pelo cabeçalho.
- Com a mesma conversa aberta [ao lado](#conversa-ao-lado), o campo de mensagem fica só no painel, e o que você digitou vai junto.
- O texto entra direto, sem a [animação de entrada](../../referencia/configuracoes-do-app.md), para o desenho não pesar.
- O tamanho e quais estão abertos ficam em `av.live.chats`, neste aparelho: das conversas na tela e das
  últimas 40 que saíram dela.

Você, as sessões do terminal, os subagentes da CLI e o resumo dos terminados não têm chat no cartão.

Cada chat aberto custa ao navegador. Com dez conversas escrevendo ao mesmo tempo, a tela continua fluida. Perto de vinte ela ainda responde
bem, mas o texto chega em passos maiores e arrastar um cartão perde fluidez se as conversas forem longas
([medições](../../contribuir/consumo-de-recursos.md#muitas-conversas-abertas-no-canvas-regras-has-e-partes-redesenhadas)).

### Exibição e vistas

**Exibição**, no alto à direita, muda o Canvas na hora:

| Opção | O que faz |
| --- | --- |
| **Arranjo** | **Para baixo** (padrão) ou **Para o lado**, com você no começo; **Por equipe**, uma coluna para cada; **Por estado**, uma coluna para quem precisa de você, roda, aguarda subtarefas, está na fila, sem atividade ou terminou |
| **Tamanho do cartão** | **Mínimo**, **Médio** ou **Completo**: atalhos para os campos abaixo |
| **No cartão, nesta ordem** | quais campos aparecem e em que ordem: arraste pela alça ou use as setas |
| **Destacar** | apaga quem não mudou código ou quem não tem custo |
| **Cor do cartão** | estado, agent, equipe ou nenhuma |
| **Linhas** e **Fundo** | retas ou curvas; pontos, grade ou liso |
| **Mostrar o que terminou agora** | liga e desliga essa parte |

- Quem espera por você ou parou de dar sinal continua em destaque em qualquer opção, com **Responder** no cartão.
- As linhas de mensagens e de revisão só aparecem nos arranjos **Para baixo** e **Para o lado**. No **Por estado**, os cartões não se
  arrastam: o lugar deles é o estado.
- As linhas curvas valem nos arranjos **Para baixo** e **Para o lado**.

Uma **vista** guarda todas essas opções com um nome. O app traz **Tudo**, **Código**, **Custos** e **Telão** (o mínimo por cartão, para
deixar em outra tela). Para criar a sua, escolha as opções, escreva um nome e clique em **Salvar vista**. Depois de mudar algo numa
vista sua, **Atualizar** grava a mudança nela, e a lixeira apaga a vista sem mexer na tela. As vistas ficam neste computador.

## Mundo

Cada equipe ou sessão do terminal tem um terreno, com uma placa que diz o nome e o que acontece ali. Os mascotes são os do
[companheiro do campo](tarefa.md#companheiro-no-campo), com os mesmos gestos.

| No desenho | O que quer dizer |
| --- | --- |
| Casa, no alto | você |
| Luz do farol sobre um mascote | ele espera por você |
| Campo, pinheiros, deserto ou neve | o projeto: cada um fica sempre com a mesma ilha, e com mais de quatro projetos elas se repetem |
| Ilha que sobe do mar | uma equipe começou |
| Mascote que pula, com confete | acabou bem há poucos segundos; depois ele descansa |
| Barco que parte e ilha que afunda | a equipe acabou, e a tarefa passa para **Terminou agora** |
| Nuvem com chuva | o provedor do modelo falhou e a CLI tenta de novo |
| Barco | subagentes da CLI trabalhando |
| Mascote cochilando, com **z z z** | passou do limite de **tarefa parada** sem dar sinal |
| Envelope voando | mensagem de um agent para outro, nos primeiros 20 segundos |
| Envelope ao lado da ilha | houve mensagem na equipe nos últimos 2 minutos |
| Moinho | serviços com processo |
| Barraca | sessão aberta no terminal |
| Bandeira e caixas | o que terminou na última hora |

- **Responder**, na placa de quem espera você, abre a pergunta ou o pedido de permissão em cima do mapa, com as opções. O nome da
  tarefa, ali, abre a conversa.
- Clique num mascote para abrir a [conversa ao lado](#conversa-ao-lado). O botão direito traz as ações da tarefa.
- Passe o mouse para ver quem é e o que faz. Numa equipe, uma trilha liga o mascote a quem delegou a ele e a quem ele delegou, e os
  outros ficam apagados.
- Arraste um terreno para mudá-lo de lugar. A posição fica em `av.live.world`, e **Arrumar** devolve todos.
- A ilha cresce com a equipe, até 12 mascotes. Passando disso, a placa mostra quantos ficaram de fora, e a Lista mostra todos. Quem
  espera por você ou tem um problema aparece antes dos outros; quem já acabou é o primeiro a sair.
- O controle no canto troca o visual, entre **Ilha**, **Pixel art** e os que você instalou pela [Loja](loja.md); é a mesma opção de
  Configurações → Trabalho → Acompanhamento. No modo escuro, é noite. Para criar outro visual, veja
  [Pacotes visuais](../../contribuir/pacotes-visuais.md).

## Equipes

Uma equipe aparece enquanto alguém dela trabalha ou está na fila, inclusive o que as suas conversas delegaram. Cada agent
mostra o que faz agora e há quanto tempo.

- Quem passa do limite de **tarefa parada** sem dar sinal muda de cor (ver [Quadro](quadro.md#o-que-cada-execução-mostra)).
  Na Lista, a equipe dele sobe.
- Com mais de três terminados, eles viram um resumo, como **10 concluídos · 1 falhou**. Clique para ver todos.
  Quem ainda tem alguém trabalhando abaixo dele, em qualquer nível, fica fora do resumo.
- Na Lista, **Fluxo** abre a conversa da equipe já no desenho dela.
- Na Lista, a linha tracejada do Canvas é uma linha no pé da equipe, como **Coordenar a entrega → Montar a página · 2 mensagens**.

### Conversa ao lado

Clicar num agent, no Canvas ou na Lista, abre a conversa dele ao lado: o histórico, o que ele faz agora e o campo para mandar
uma mensagem ou responder a uma pergunta, sem sair do Ao vivo. Vale também para uma subtarefa. Arraste a borda para mudar a
largura, que fica guardada.

Numa sessão do terminal, o painel mostra só as últimas linhas, porque ela roda fora do app; o ícone abre a tela dela.

**Terminou agora** mostra as tarefas e conversas que acabaram na última hora, até cinco.

## Estado das sessões do terminal

Em **Configurações → Conexões → Ligar as CLIs**, ative **Eventos de sessão** por CLI para o Claude Code,
Codex, Oh My Pi ou Antigravity (também disponível em Sistema). Abra uma nova sessão no terminal depois da instalação.
Se o Codex pedir confirmação, revise e autorize o hook em `/hooks`. No Windows, os hooks do Codex e do
Antigravity usam o Windows PowerShell (o do Antigravity não foi testado lá). Os hooks do Claude Code e do Oh My Pi abrem o AV diretamente.

Com eventos, uma sessão de projeto cadastrado aparece na abertura e passa por **Em execução**,
**Aguardando prompt** e **Encerrada** de acordo com o ciclo da CLI. No Antigravity, a sessão aparece na primeira
mensagem, e não há aviso de encerramento. Se um evento se perder ou a CLI fechar
abruptamente, o estado do hook expira em 30 minutos e o Mural volta a usar a atividade recente do histórico.
**Aguardando prompt** deixa de valer quando o histórico da sessão, ou de um subagente dela, é gravado mais
de 5 segundos depois do sinal: o aviso do turno seguinte pode ter se perdido, e o app não supõe que ela está
em execução. A sessão fica sem estado até o próximo
evento do hook. Veja também [Em segundo plano](#subagents-em-segundo-plano). Sessões encerradas seguem a janela de atividade do Mural. A varredura do histórico também preenche a
conversa, o modelo e os subagentes assim que os encontra.

Os hooks enviam só o agente, o ID da sessão, a pasta, o evento e, no fim do turno, quantos subagents seguem em
segundo plano (só o número) ao daemon local. Precisam de um daemon
em execução e de um binário `av` da mesma versão. O daemon ignora eventos de CLIs desativadas. As tarefas
gerenciadas pelo agent-vision continuam aparecendo pelos próprios eventos de tarefa.

### Subagents em segundo plano

Quando o turno do chat principal acaba com subagents ainda trabalhando, a sessão fica **Em segundo plano · N**,
com uma ampulheta, e não em **Aguardando prompt**. N é quantos rodavam no fim daquele turno: não diminui
enquanto eles acabam, só no fim do próximo turno. Quando um subagent acaba, a CLI acorda a sessão, que volta a
**Em execução** e depois a um dos dois estados.

- O histórico dos subagents andar não muda o estado. Uma resposta nova da própria sessão, mais de 5 segundos
  depois do sinal e sem evento do hook, o apaga, como em **Aguardando prompt**.
- Os 30 minutos contam da última gravação de um subagent: um subagent longo que segue gravando mantém o estado.
  Um que fique mais de 30 minutos sem gravar nada (um comando longo, por exemplo) deixa o estado expirar.
- Só o Claude Code informa isso, e foi verificado na versão 2.1.332 em `claude -p`. No Codex, no Oh My Pi, no Antigravity e em
  versões do Claude Code que não informem, o fim do turno continua sendo **Aguardando prompt**.
- Só subagents contam. Um comando Bash em segundo plano (que o Claude Code informa como `shell`) não muda o
  estado, e a sessão aparece como **Aguardando prompt**.

## Sessões do terminal

As sessões das CLIs mexidas há pouco entram embaixo de você no Canvas e depois das equipes na Lista, com o que fazem agora, o
projeto e o modelo. "Há pouco" é a **Janela de sessão ativa no Ao vivo** (Configurações → Trabalho → Acompanhamento: 1, 2, 5, 10, 15, 30
ou 60 min; padrão 5 min). A sessão encerrada sai da tela. A sessão de uma tarefa do av não aparece à parte, porque a tarefa já
está aqui.

## Ajudantes

Os subagentes que a própria CLI abre (a ferramenta `Agent` do Claude Code, por exemplo) aparecem embaixo de quem os abriu,
numa tarefa ou numa sessão do terminal, com a última coisa que fizeram. Clicar abre a conversa deles.

- Numa tarefa, valem os que trabalham e os que terminaram nos últimos 5 min
  ([subagentes da CLI](tarefa.md#subagentes-da-cli)). Numa sessão, os mexidos na mesma janela, no máximo 12.
- Um subagente não é uma tarefa do agent-vision: não conta nos limites de subtarefas.
- Um subagent ativo mantém a sessão mãe na tela mesmo com o arquivo dela parado.

## Jobs e serviços

- Os **jobs em segundo plano** (operações da [Atividade](atividade.md)) mostram o andamento e o botão de cancelar.
  **Configurações → Trabalho → Acompanhamento** desliga.
- Os **serviços com processo** mostram o estado, a porta (com link), a memória e a CPU
  ([Consumo de recursos](../../referencia/consumo-de-recursos.md)) e os botões de abrir o log na janela **Serviços**,
  reiniciar e parar. **Configurações → Serviços → Mostrar o consumo dos serviços** desliga a memória e a CPU. A janela em si
  está em [Serviços](../servicos.md).
