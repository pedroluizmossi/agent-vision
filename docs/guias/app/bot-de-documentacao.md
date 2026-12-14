---
id: bot-de-documentacao
title: Bot de documentação
title_en: Documentation bot
category: automation
order: 30
icon: BookCheck
---

# Revisão de documentação

A revisão de documentação é uma das ações que um [bot](bots.md) pode tomar quando um PR é aberto ou ganha
commit novo; o modelo **Revisor de documentação** do assistente de novo bot já vem com ela ligada.

Uma mudança num repositório pode deixar errada uma promessa feita em outro: o PR da API muda a validade do
token de 24 horas para 1 hora, e o portal continua dizendo 24 horas. A revisão lê um PR do
GitHub, consulta a documentação dos projetos vinculados e aponta, com citação, cada passagem que ficou errada.
Depois prepara a edição no projeto de destino, e você publica. As razões do desenho estão na
[decisão 0033](../../contribuir/decisoes/0033-bot-de-documentacao.md); as rotas, em
[API REST](../../referencia/api-rest.md#bots-e-vínculos).

A revisão trabalha em três fases separadas, e só a primeira é automática:

| Fase | O que acontece | Quem inicia |
| --- | --- | --- |
| **Analisar** | um agent só leitura confere o PR contra a documentação e dá o parecer | você (**Analisar PR** na tela do bot), ou o gatilho de PR do bot |
| **Preparar** | a lacuna vira um item planejado no projeto de destino, executado numa worktree de lá | você (ou o daemon, se o vínculo permitir) |
| **Publicar** | a edição pronta vira um PR no repositório de destino | sempre você |

Precisa do [`gh`](../integracoes/github.md) com login: o daemon lê o PR, o branch padrão e as releases por
ele, e publica com ele. Só GitHub.

## Ligar no bot

Crie o bot pelo modelo **Revisor de documentação** ou, num bot que já existe, em **Editar → Gatilhos**, ponha
os eventos **PR aberto** e **Commit novo no PR** com a ação **Revisão de documentação** (ver [Bots](bots.md)).
No passo **Agent e missão** do assistente, um bot que revisa documentação tem dois presets a mais:

- **Preset do analista**: o agent, o modelo e o esforço da análise. Roda sempre só leitura, sem as ferramentas
  de orquestração, qualquer que seja a autonomia do preset. Sem ele, vale o preset do bot; sem os dois, o agent
  padrão do app.
- **Preset do editor**: o das tarefas de edição no projeto de destino.

Um bot pausado não abre pedidos novos e a vigia deixa de acompanhar os PRs dele; **Analisar PR** continua.
A revisão não tem conversa nem memória: o que passa de um PR para outro são as lacunas abertas, como dado.

## Vínculos

Os vínculos são cadastrados em **Bots → Vínculos** e valem para todos os bots que os usam (ver
[Bots](bots.md#vínculos)). Na revisão, o vínculo diz "mudanças públicas no projeto de origem podem afetar o projeto de destino". Os dois precisam
estar cadastrados como projetos, e a origem precisa ter o remote do GitHub do PR. Origem e destino iguais é a
documentação do próprio repositório. Cada vínculo tem:

| Campo | Para quê |
| --- | --- |
| **Papel** | texto livre (`portal`, `sdk`, `readme`) que vai para o prompt e para a tela |
| **O que o analista lê no destino** | padrões (`**`, `*`, `?`) relativos à raiz do repositório; vazio vale `**/*.md` e `**/*.mdx` |
| **Superfície pública da origem** | os arquivos da origem cuja mudança importa; vazio vale todo arquivo alterado |
| **Edição** | **Desligada** (só aponta), **Propor** (você clica em Preparar edição) ou **Permitida** (o daemon prepara sozinho) |
| **Teto de autonomia** | o máximo da tarefa de edição, nunca `full`; vale o menor entre ele, o preset do editor e o [teto do projeto](projeto.md) |
| **Publicar sem aviso** | **Na hora**, **Depois do merge da origem** ou **Depois do release da origem** (o padrão); antes disso, publicar pede confirmação |
| **Instruções deste vínculo** | vão para o analista e para o editor, depois das do projeto |

Quem diz onde procurar é o vínculo, nunca o modelo. Remover um vínculo (ou trocar o destino dele) deixa as
lacunas pendentes daquele destino **Sem vínculo**.

## Pedir uma análise

Com o gatilho de PR ligado, a vigia pede a análise sozinha. Para pedir à mão: na tela do bot, **Analisar PR**, ou **Analisar documentação de um PR** na
[paleta](atalhos-e-paleta.md). Cole o endereço do PR (`https://github.com/dono/repo/pull/42` ou
`dono/repo#42`). O daemon lê o PR pelo `gh`, abre um **pedido** para ele e roda a análise em segundo plano,
na janela [Atividade](atividade.md) como **Análise de documentação**. Pedir de novo o mesmo PR abre o mesmo
pedido.

A análise:

1. lê o diff e os arquivos alterados no head do PR, e de cada destino os arquivos permitidos no commit do
   branch padrão local, com `git2`, sem checkout;
2. extrai do diff os valores e nomes que mudaram (com variantes de unidade: `24h`, `24 horas`, `86400`...) e
   procura trechos nos destinos pelo valor antigo e pelo assunto;
3. monta um pacote com isso numa pasta de dados do daemon e pergunta ao analista, que roda nessa pasta;
4. confere a resposta: toda citação precisa existir, literal, no arquivo do commit registrado.

O pedido acompanha o PR, não um commit. Cada commit analisado é uma análise; um commit novo deixa a anterior
**superada**. **Reanalisar** refaz o commit atual numa geração nova.

## Ler o parecer

O parecer mostra o PR, o commit analisado, o veredito e o custo:

| Veredito | Quer dizer |
| --- | --- |
| **Precisa atualizar** | algum destino tem uma passagem que ficou errada |
| **Incompleto** | algum destino não pôde ser lido, e nenhum outro pede atualização |
| **Indeterminado** | o analista não teve como decidir (o que faltou fica em **Falta para decidir**) |
| **Coberto** | a documentação já diz o fato novo |
| **Sem impacto** | a mudança não toca nenhuma promessa documentada (com o motivo) |

- **Cobertura por destino**: o commit lido, quantos arquivos e o estado de cada destino. **Não consultado**
  (não foi possível ler) é bem diferente de **Consultado, sem menção** (leu e não fala do assunto), e nunca
  conta como coberto. Quando o checkout local está atrás do GitHub, o parecer avisa e mostra os dois commits.
- **O que mudou**: os fatos, com o antes e o depois e a evidência na origem.
- **Lacunas**: cada uma com a citação (`caminho:linhas @commit`), o porquê e a proposta. **Promessa
  derivada** marca a passagem que não cita o valor antigo mas depende dele ("renove a cada 12 horas").
- **Citações recusadas**: o que o modelo citou e o daemon não achou no arquivo. Não contam para nada.
- **Análises anteriores** e o **Histórico** do pedido. O texto de cada evento do histórico é gravado em
  português e só aparece com o app em português; nos outros idiomas fica o tipo do evento.

O parecer é sempre o do commit atual do PR: se a análise dele está rodando ou falhou, é isso que aparece, e a
análise de um commit anterior fica em **Análises anteriores**. Só quando o commit atual ainda não tem nenhuma
análise o parecer mostra a anterior, com o aviso de commit novo. Com a tela aberta, o parecer, os pedidos, as
pendências e o histórico são relidos a cada 30 segundos, para mostrar o que a vigia mudou.

Em cada lacuna, **Útil** ou **Falsa** registra se ela estava certa, e **Ignorar** a tira das pendências com um
motivo. Vale também para a lacuna já publicada: o PR do destino continua aberto no GitHub, e fechá-lo é com
você.

## Pendências

A aba **Pendências** junta os pedidos com lacunas ainda pendentes, na ordem do que mais pesa: em produção
sem documentação primeiro, depois mesclado, depois aberto, cada grupo do mais antigo para o mais novo. Quando
o daemon não acha a release que contém o merge, **Marcar como em produção** faz isso à mão.

A lacuna segue o PR:

- PR fechado sem merge: as lacunas abertas ficam **Obsoletas** (o que já foi publicado não é desfeito). Se o
  PR for reaberto no GitHub, o pedido volta a **Aberto** e a ser acompanhado;
- commit novo que muda o fato de uma lacuna já em edição: ela fica **Desatualizada**, para você decidir;
- duas origens que exigem valores diferentes na mesma passagem: **Conflito**;
- a lacuna só fica **Feita** quando a citação antiga sumiu do branch padrão do destino.

## Preparar e publicar

**Preparar edição** cria um item planejado no [backlog](backlog.md) do projeto de destino ("Docs: ...", com a
citação, o porquê, a proposta e o link do PR) e o executa numa worktree de lá, como qualquer tarefa: valem as
instruções, as conexões e o teto do destino. Duas lacunas no mesmo arquivo viram dependência: a segunda
espera a primeira. Com a edição **Permitida** no vínculo, a vigia prepara sozinha as lacunas novas.

Quando a tarefa termina e a worktree fica para revisão, a lacuna fica **Pronta para publicar**, com os
arquivos que a edição mudou no cartão. **Publicar** confirma antes, mostrando esses arquivos (o que vai para o
PR), e cria a branch `av/docs-...` e o commit pela API do GitHub (sem `git push`, que rodaria a configuração e os
hooks de uma pasta que um agent editou) e abre o PR no repositório de destino, citando o PR de origem. Antes
do que o vínculo pede (merge ou release da origem), o app avisa e pede **Publicar mesmo assim**. O bot nunca
faz merge.

Publicar só envia arquivos que casam com o que o analista lê no vínculo, e nunca CI, build ou script
(`.github/`, workflows, scripts de shell...): uma edição que mexeu em outro arquivo é recusada com a lista. Se a
edição mudou depois de ficar pronta, publicar também recusa e mostra os arquivos novos para você conferir.
Publicar de novo (depois de o PR do destino ser fechado sem merge, a lacuna volta a **Pronta para publicar**)
só move a branch `av/docs-...` se ela ainda estiver no commit que o bot pôs lá: commits de outra pessoa no PR
nunca são sobrescritos.

## A vigia

A cada `AV_DOCBOT_WATCH_SECS` segundos (padrão 300, mínimo 60, `0` desliga; ver
[Variáveis de ambiente](../../referencia/ambiente.md#programas-externos)), o daemon relê pelo `gh` os pedidos
dos bots não pausados que ainda não terminaram ou têm lacunas pendentes:

- commit do PR sem análise rodando nem concluída: nova análise. Também vale para o commit visto enquanto outra
  análise rodava ou cujo preparo falhou; a análise que você cancelou ou que o daemon interrompeu ao cair espera
  o **Reanalisar**, e depois de duas falhas no mesmo commit também;
- merge, fechamento e release: o estado do pedido e das lacunas;
- tarefa de edição pronta: a lacuna fica pronta para publicar; PR publicado e mesclado, com a citação antiga
  fora do branch padrão: a lacuna fica feita;
- lacuna nova de vínculo com edição **Permitida**: prepara a edição, uma vez.

Um pedido mesclado não muda mais: a vigia só acompanha as edições em preparo e os PRs publicados dele e, enquanto
alguma lacuna pendente espera a release da origem (vínculo **Depois do release da origem**), procura a release, a
cada passada no primeiro dia e depois no máximo a cada 6 horas, para poupar a cota do GitHub. Sem nada disso,
o pedido mesclado deixa de ser relido; **Atualizar** relê na hora.

É só leitura periódica, sem webhook de entrada. **Atualizar**, no parecer, faz a mesma releitura na hora (com
uma análise do pedido rodando, só relê a tela). Reiniciar o daemon no meio de uma análise a deixa
**interrompida**; **Reanalisar** refaz.

## Limites conhecidos

- **Não é sandbox.** O analista roda só leitura na pasta do pacote, mas o modo só leitura das CLIs não confina a
  leitura a uma pasta: o pacote reduz o alcance.
- Achar a promessa derivada depende da busca pelo assunto. Com trechos demais o pacote é cortado (o parecer
  marca o destino) e o custo sobe.
- O destino é lido do checkout local. Se ele está atrás do GitHub, o parecer avisa, mas a leitura é a local:
  atualize a pasta e reanalise.
- Só GitHub, pelo `gh`. Azure DevOps e webhooks de entrada ficam de fora.
- O texto do PR, o diff e a documentação são tratados como dado não confiável: o daemon limita os tamanhos e
  nunca executa nada deles.
