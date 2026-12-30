---
id: backlog
title_en: Project backlog
category: work
order: 30
icon: Layers
routes: ["/projects/$projectId/backlog"]
---

# Backlog do projeto

O backlog organiza o trabalho de um projeto em **épicos**, **features** e **tarefas de trabalho**, sem abrir
uma CLI. Ele fica na visão **Plano** do quadro ([Planejamento](planejamento.md#o-plano)): abra pelo quadro, pela
visão do projeto ou cadastre um item por **Novo trabalho → Novo item de trabalho** (o
formulário e o assistente de planejamento estão em [Delegar tarefa](delegar.md)). As regras de fundo estão nas
decisões [0016](../../contribuir/decisoes/0016-planejamento-e-execucao-de-tarefas.md) e
[0018](../../contribuir/decisoes/0018-feature-executada-por-um-coordenador.md).

O estado do item diz **o que falta entregar**: aberto, em andamento, esperando, em revisão ou aceito. O
estado da execução (a tarefa do agent) diz o que a CLI está fazendo. Um agent terminar bem não aceita o item:
a execução precisa declarar a entrega pronta, com uma evidência por critério de aceite.

## Delegar uma tarefa

Numa tarefa de trabalho, **Delegar execução** abre o Delegar com o título, a descrição e os critérios. Quando
o agent declara a entrega e o turno termina bem, a tarefa é aceita, ou vai para **em revisão** se exigir
revisão ou integração. Quando é o agent-vision que mescla a worktree da execução, a integração exigida já está
feita, e o detalhe não pede para você confirmar. Em revisão, **Aceitar item de trabalho** fecha a tarefa e **Pedir ajustes** a devolve com
uma mensagem para a execução. Em espera, **Responder** manda a resposta à execução.
Uma tarefa que depende de outra só pode ser delegada depois que a outra for aceita.

**Marcar como feita sem execução** serve só para trabalho feito fora do agent-vision: nenhum agent roda, a
tarefa é aceita na hora e as dependentes são liberadas. Pede confirmação.

### Sugerir critérios

Num item sem critérios de aceite, **Sugerir critérios** (no detalhe e no menu do item) abre o editor com o
pedido já escrito no assistente de planejamento. Você envia, lê a proposta, aplica o que servir e salva. Nada
é gravado antes de **Salvar item de trabalho**, e o botão some quando o item tem pelo menos um critério.

### Diagnosticar antes de consertar

Para defeitos, marque **Diagnosticar antes de consertar** no editor da tarefa. A execução responsável passa a
trabalhar em duas etapas:

1. **Diagnóstico.** O agent recebe a orientação de não alterar arquivos, investiga e registra com
   `diagnose_work_item` a causa mais provável com a evidência, como reproduzir, o conserto que propõe e o que
   não conseguiu confirmar. A tarefa fica **esperando**, com o diagnóstico no detalhe do item.
2. **Conserto.** Você lê e usa **Responder**: a resposta libera o conserto, corrige o rumo ou encerra o assunto.
   Só o turno aberto pela resposta pode declarar a entrega.

O daemon garante três coisas:

- **A ordem.** Sem diagnóstico registrado, `finish_work_item` é recusado, e no turno do diagnóstico também.
- **Diagnóstico sobre código intacto.** Se algum arquivo da pasta mudou desde o começo do turno, o registro é
  recusado até a mudança ser desfeita. Se o agent mexer depois de registrar, o item avisa: "a execução alterou
  arquivos antes da sua liberação".
- **Quem libera é você.** Enquanto o diagnóstico espera, a coordenadora de uma feature não consegue responder
  à executora.

A comparação usa o git: sem repositório ela não acontece, e numa tarefa que roda na pasta do projeto, sem
worktree, uma edição sua durante o turno conta como mudança. O diagnóstico fica com o item entre as tentativas
e é apagado quando o item é reaberto.

Um item trazido da fonte como tarefa já vem com a opção marcada quando o tipo dele lá é `Bug`; desmarque no
editor se não quiser.

## Executar uma feature

Numa feature (ou num épico), **Executar feature** abre o Delegar com o preset coordenador e um prompt com a
lista das tarefas. O coordenador não implementa: ele delega cada tarefa liberada a um agent (pelo preset
Implementador, por exemplo), espera, traz o trabalho das worktrees com `merge` e, a cada aceite, delega as
tarefas que dependiam da aceita. Cada subtarefa fica ligada à sua tarefa no backlog, que anda sozinha.

- O preset vem de **Configurações → Planejamento → Preset que executa features** (padrão: o preset padrão **Tech lead**, mesmo renomeado). Ele precisa
  poder delegar a outros presets.
- Tarefas que exigem revisão esperam você. Quando o aceite libera uma tarefa que estava bloqueada no início
  da coordenação e ainda não tem execução, o daemon chama a mesma coordenadora para continuar. Esse turno
  pode ter custo. O aceite do último filho leva o conjunto para revisão sem abrir outro turno.
- A pausa do projeto segura a retomada. Ao reativar o projeto ou reiniciar o daemon, ele confere o que ainda
  está pendente. Cancelar a coordenação desfaz as retomadas pendentes.
- Se a coordenadora encerrou o turno com uma pergunta e, depois, o seu aceite liberou tarefas, ela é
  retomada mesmo assim: a pergunta costuma ser sobre o próprio aceite. O aviso manda seguir se era isso e
  repetir a pergunta no fim do turno se era outra coisa.
- Reabrir uma tarefa do plano também retoma a coordenadora que encerrou o turno com uma pergunta: ela costuma
  pedir a reabertura, porque um agent não devolve o que você aceitou. Sem pergunta em aberto, reabrir não abre
  turno. Se a tarefa reaberta é dependência de outra que espera o seu aceite, aceite a outra antes: o aceite
  exige as dependências aceitas.
- Na Orquestração e no painel do plano, a pergunta da coordenadora aparece em **Precisa de você** com o começo
  do texto, um campo para responder ali mesmo e, quando há tarefas aceitas, **Reabrir a tarefa aceita**.
- Se você editar a tarefa dependente, ela sai da retomada automática. Editar a feature ou o épico coordenado
  invalida as retomadas daquela coordenação. Use **Executar de novo** para trabalhar com o novo plano ou
  quando a execução anterior falhou ou teve a worktree encerrada.
- Se a CLI informar que a sessão da coordenadora não existe mais, o daemon tenta uma vez abrir outra
  sessão na mesma execução. Reconstrói o contexto com o pedido, os critérios, as dependências, as execuções
  e as evidências. A conversa anterior continua no histórico. Falha de login, erro genérico ou falha após
  início do trabalho não provocam essa nova tentativa.
- Se a revisão do coordenador achar um problema numa tarefa já entregue, ele a **devolve**: a tarefa volta a
  andar com a nota "Devolvido pela coordenadora", e o ajuste roda na mesma conversa ou, se o trabalho já foi
  mesclado, numa nova tentativa da mesma tarefa. Uma tarefa que você aceitou ele não reabre.
- Quando todas as tarefas são aceitas, a feature vai para **em revisão**. O aceite da feature é seu.
- Até 10 tarefas andam ao mesmo tempo, o limite de subtarefas por árvore. Para mudar, abra **Configurações → Sistema**
  (ver [Orquestração](../orquestracao.md#limites-por-árvore)).

### Supervisão de execuções

Quando chega o resultado de uma tarefa planejada e a coordenadora está livre, o daemon verifica a atribuição e o estado do item. Fila, espera por filhos, aprovação e silêncio da CLI não disparam recuperação. Uma pergunta segue para a coordenadora com as demais entregas prontas. Ela deve responder usando decisões já registradas no plano e juntar as dúvidas restantes para o usuário.

Após erro de rede, limite temporário, interrupção ou estouro do prazo, o daemon pode repetir o turno na mesma execução e pasta. O padrão é uma repetição após dez segundos. A mesma falha sem mudança de evidência interrompe as repetições. O cancelamento do usuário permanece cancelado. A coordenadora pode pedir até duas correções por item, inclusive ao abrir outra execução. Responder a uma pergunta não consome uma correção. O total de respostas automáticas é limitado ao número de correções mais uma.

Para permitir redistribuição, configure `AV_WORK_FALLBACK_PRESET` com o UUID de um preset autorizado que use outra CLI. Ele pode assumir quando o executável falta, a autenticação falha ou as repetições acabam. A alternativa respeita o teto de autonomia anterior. A execução substituída continua no histórico. Se era isolada, a nova ganha outra worktree, sem incorporar automaticamente alterações da anterior. Confira o diff antes de integrar. Sem alternativa válida, a falha chega à coordenadora. Consulte os [limites](../../referencia/ambiente.md) e veja os valores ativos em Configurações → Sistema.

## Verificação da entrega

Sem suíte, a evidência de cada critério é o que o próprio agent escreveu. Para ter uma conferência que não
depende da palavra dele, escolha a **suíte que confere cada entrega** em
[Entregas planejadas](projeto.md#entregas-planejadas): uma das suítes fixas da tabela de
[verificação integrada](#verificação-integrada) ou **Outro comando**, que você escreve (`pnpm test`, `pytest -q`) e que roda pelo
shell do daemon, como um [serviço](../servicos.md). Só você escolhe a suíte; o agent não passa comando nem
argumento.

Com a suíte escolhida, `finish_work_item` roda a suíte na pasta da execução antes de registrar a declaração:

- **Falhou** (ou não achou nenhum teste): nada é declarado e o agent recebe o fim da saída para corrigir e
  chamar de novo.
- **Passou**: a prova fica presa ao commit e aos arquivos conferidos. Se o código mudar depois, a prova cai:
  a declaração é recusada no mesmo turno, e no fim do turno o item volta a **esperando**.

O detalhe do item mostra o resultado, o comando e em qual rodada passou. A suíte vale para a tarefa que
escreve código e responde por um item. Ficam de fora a tarefa só leitura e a executora de um plano que já
[verifica o conjunto integrado](#verificação-integrada). A pasta precisa ser um repositório git.

**Tarefa comum.** Uma delegação solta, sem item no backlog, não declara entrega. Nela a suíte roda quando o
turno termina bem e o resultado aparece como aviso na conversa, com o fim da saída se falhar. Nada volta ao
agent sozinho: você decide se manda corrigir. Tarefa só leitura, conversa e revisão ficam de fora.

O que isso não garante: o agent pode enfraquecer ou apagar um teste para a suíte passar. A revisão do diff
continua sendo o que pega isso. A decisão está na
[0044](../../contribuir/decisoes/0044-verificacao-por-execucao-e-desfechos.md).

## Verificação integrada

Para verificar uma feature ou um épico, inicie a coordenação em uma worktree isolada. Use isolamento também nas tarefas. Num plano isolado, cada entrega precisa ser declarada, revisada (quando a tarefa exige) e integrada na worktree da coordenadora. A suíte do conjunto é opcional ([ADR 0046](../../contribuir/decisoes/0046-perfis-e-etapas-de-orquestracao.md)): sem ela, ou com ela falhando, o plano ainda pode ir para a sua revisão.

Cada executora declara evidências por critério com `finish_work_item`. Quando a tarefa exige revisão, a coordenadora pede `delegate(review)` sobre a entrega parada. O revisor recebe o diff e os critérios, pode rodar os testes e termina com a [ficha da revisão](#ficha-da-revisão). Só uma ficha aprovada, num turno que acabou bem e sem pergunta, libera essa revisão. A coordenadora recebe os problemas junto com a entrega, devolve por `send` e integra por `merge` na própria worktree. O quadro só libera o aceite depois da integração. Quando o item não exige a sua revisão, o merge conclui a entrega automaticamente, inclusive com **Exigir integração antes do aceite** ligado: o merge é essa integração. As tarefas que dependiam dela ficam liberadas.

### Ficha da revisão

O revisor registra o resultado em campos, com a ferramenta `finish_review`:

- se aprova ou não;
- cada problema, com gravidade (**Grave**, **Média** ou **Leve**), arquivo, linha e como consertar;
- o que ele conferiu.

O daemon confere a ficha na hora e a devolve ao revisor quando falta algo. Com um problema grave ou médio, ela não pode ser
aprovada; os leves entram como sugestão. A ficha aparece na conversa do revisor e, no plano, ao abrir a entrega na
**Central de orquestração**. O revisor que não alcança a ferramenta ainda pode terminar a resposta com `AV_APPROVED` ou
`AV_CHANGES` numa linha só. Com as duas coisas, vale a ficha. A decisão está no
[ADR 0089](../../contribuir/decisoes/0089-ficha-da-revisao-e-etapas-finais.md).

### Entrega sem alterações e relatório final

Uma entrega que não alterou nenhum arquivo, como a de uma tarefa que só confere, também passa por `merge`: a worktree encerra como integrada, sem commit novo, e o item é liberado. A declaração e a revisão exigida continuam valendo. O `discard` dessa entrega faz o mesmo; sem a revisão exigida, ou com mudanças depois da declaração, ele só descarta, e o item continua esperando a integração.

Para uma revisão final que só entrega um relatório, a coordenadora delega uma tarefa do plano com `work_item`, `autonomy: read_only` e `isolated: true` depois de integrar as implementações. Essa tarefa não deve exigir outra revisão nem integração própria. A executora declara as evidências na versão integrada, sem criar um commit. O daemon compara o HEAD e a árvore de arquivos com os da coordenadora. Se o conjunto mudar, a verificação exige uma nova revisão.

No painel do plano, autorize uma suíte apenas em projetos confiáveis. Ela executa **código do projeto com as permissões do usuário**, inclusive alterações dos agents. A escolha vale para novas tentativas dessa coordenação.

| Opção | Comando |
| --- | --- |
| `cargo` | `cargo test --locked` |
| `java` | `mvn -B test` (o Maven do `PATH`; o `mvnw` do projeto não roda) |
| `node` | `node --test` |
| `python` | `python3 -I -B -m unittest discover` (no Windows, `python`) |
| `go` | `go test ./...` |

Fora o `cargo`, cada suíte vem do [perfil de serviço](../servicos.md) da linguagem, que também diz quando a saída
mostra que nenhum teste rodou: essa rodada não vale como prova, mesmo com código 0.

Com uma suíte autorizada e as entregas aceitas e integradas, a coordenadora pode chamar `verify_plan` sem argumentos. Se o teste falhar, ela recebe o trecho final da saída filtrada para pedir a correção, integrar e testar de novo. Mudanças no código, inclusive sem commit, podem invalidar a prova. Arquivos ignorados e dependências externas ficam fora da comparação Git. Confira a cobertura da suíte e o resumo antes de aceitar. O aceite do objetivo continua sendo seu.

## Trabalho contínuo

Na página do projeto, **Trabalho contínuo** deixa o daemon iniciar sozinho as tarefas planejadas do
projeto. Começa desligado. São três modos:

- **Desligado.** Nada inicia sozinho.
- **Simulação.** O daemon calcula as mesmas decisões e mostra o que iniciaria e por quê, sem abrir nada.
- **Ativo.** O que a decisão autoriza é iniciado, uma execução por tarefa.

A política diz o que está autorizado:

- **Quem executa.** Um preset, ou os padrões do projeto. A execução roda sem ninguém olhando: a autonomia é a
  do preset (sem um, Total), e nunca passa da que o projeto permite aos terminais.
- **Fontes.** **Criadas aqui** são os itens feitos no agent-vision. Cada provedor de um item trazido de fora
  aparece na lista quando há um item dele no plano, e vem desmarcado.
- **Dias e horário.** Na hora do computador. Início e fim iguais valem o dia inteiro, e a janela pode virar a
  meia-noite. A madrugada é do dia em que a janela abriu: de segunda a sexta, das 22h às 6h, a noite de sexta vai até
  sábado às 6h, e a madrugada de segunda fica de fora. Pelo menos um dia fica marcado: para parar, use o modo **Desligado**.
- **Teto por hora.** Quantas execuções o projeto abre por hora, até o teto do daemon
  ([`AV_BOT_RUNS_PER_HOUR`](../../referencia/ambiente.md)).

O que nunca dispara:

- **O que já existia.** Ligar a política, ou autorizar uma fonte, marca como anterior todo item daquela fonte
  que já está no plano. Só uma tarefa criada ou editada depois é iniciada. Reiniciar o daemon não muda isso.
- **A mesma demanda duas vezes.** A chave é o projeto, a origem e a versão do pedido (título, descrição,
  critérios e dependências). Uma versão que já abriu execução não abre outra, nem depois de falhar. Editar o
  pedido é uma versão nova.
- **Feature e épico.** Só tarefas iniciam sozinhas. Uma tarefa de uma feature com coordenadora rodando fica com
  ela.
- **Tarefa com dependência sem aceite**, projeto pausado, fora da janela ou acima do teto.
- **Item de fora que um bot já atendeu** pelo gatilho de item novo, mesmo que ele só tenha comentado ou triado: para
  seguir com o item, execute-o você. O contrário também vale: o
  gatilho pula o item que o trabalho contínuo já iniciou, e o histórico do bot registra.

Uma tarefa nova espera dois minutos sem mudar antes de iniciar, para a execução não abrir enquanto você ainda
escreve o item. Se o pedido mudar com alguém trabalhando nele, a lista mostra a sobreposição e nada é aberto.

A lista de decisões traz o motivo de cada item, e **Iniciadas pelo trabalho contínuo** liga para as execuções
abertas. Uma abertura que falha fica marcada e não se repete. O trabalho contínuo usa o relógio dos
agendamentos: com `AV_SCHEDULES=0` nada inicia, e a tela avisa. Passar de simulação para ativo inicia o que a
simulação estava mostrando.

Ligar e mudar a política é só do token mestre: plugins e tokens com escopo não alcançam.

## O pai acompanha os filhos

- Uma tarefa que começa põe a feature em andamento.
- Com todas as tarefas aceitas, a feature vai para revisão (sem coordenador rodando nela e sem verificação integrada pendente).
- Reabrir uma tarefa, ou criar uma tarefa nova numa feature aceita, devolve a feature para em andamento.

## Backlog externo

Um item pode ser vinculado a uma issue do GitHub ou a um work item do Azure DevOps, com políticas de
sincronização por provedor (**Políticas de sincronização**). No modo manual, aceitar localmente não fecha o
item remoto. Em **Tipos trazidos da fonte**, a mesma política diz em que nível cada tipo é trazido; sem linha,
Epic vira épico, Feature, User Story, Product Backlog Item e Requirement viram feature e o resto vira tarefa,
sem diferenciar maiúsculas. Ver [GitHub](../integracoes/github.md) e [Azure DevOps](../integracoes/azure-devops.md).
