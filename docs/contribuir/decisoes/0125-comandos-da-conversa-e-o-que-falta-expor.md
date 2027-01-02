# 0125. Comandos da conversa, e o que faltava expor aos plugins

- **Estado:** proposta, com a implementação na mesma mudança
- **Data:** 2027-01-01

## Contexto

O menu `/` da conversa só mostra o que a CLI informou: muda de uma para outra e fica vazio antes do primeiro turno. O agent-vision já tem um
motor para trabalho em etapas, os [workflows](0092-workflows-que-rodam-sozinhos.md), mas para usar um deles é preciso sair da conversa,
escrever de novo o que ela já diz e trazer o resultado de volta. Uma execução parte sempre da pasta do projeto, então não vê o que uma
conversa isolada mudou.

Um levantamento do que os plugins alcançam achou outras lacunas. Um plugin de revisão não lia o diff de uma tarefa. O gancho `before_merge` só
permite ou veta, sem dizer o que está errado e onde. Os eventos contam que um serviço caiu, mas não havia como consultar o estado dele. O pull
request só saía dentro da tarefa inteira, com a conversa junto, e os outros do repositório não saíam.

## Decisão

### Comandos da conversa

1. **Um comando é um workflow, e não um motor novo.** O app traz três (`/av:fix`, `/av:optimize` e `/av:review`), em YAML embutido. Um workflow da
   biblioteca vira um comando com `command:`, e o do usuário toma o lugar do que vem com o app.
2. **O nome tem sempre um prefixo**: `av:` para os do app e os do usuário, o id do plugin para os dele. Sem isso, um `/review` nosso esconderia o
   do Codex.
3. **É uma contribuição (`[[contributes.chat_commands]]`), e não uma capacidade.** Numa capacidade o core pergunta e um provedor responde. Um comando
   é algo que vários plugins acrescentam ao mesmo tempo, como os eventos da [0081](0081-avisos-modelos-e-eventos-em-plugins.md).
4. **O comando de um plugin roda um workflow da biblioteca ou é atendido por ele** (`chat/command`). Para rodar um workflow ele precisa do escopo
   `workflows:run`, e vale o teto de autonomia dele.
5. **O daemon reconhece a mensagem antes da CLI**, na rota que toda mensagem usa. O app e a `av send` ganham os comandos sem código próprio.
6. **A execução trabalha onde a conversa trabalha.** Numa conversa isolada, a worktree dela faz o papel da pasta do projeto: os passos a
   usam, a cópia nova de um passo nasce dela, e ela nunca é encerrada no fim.
7. **O contexto é pedido, e vai como dado.** O workflow diz em que entrada quer o texto do comando e em qual quer o fim da conversa, que
   chega entre `<data>`.
8. **Só o usuário roda um comando**, numa conversa parada, e nunca com mais acesso do que ela tem. Parada porque o agent e os passos mexeriam
   na mesma pasta. Pelo mesmo motivo, só um comando roda por vez em cada conversa, e ela não aceita mensagem enquanto um passo com acesso
   total trabalha. Parado numa pergunta, o passo não segura a conversa, e aprovar ou refazer espera o agent dela terminar. O trecho da conversa que a execução guarda só sai para o token mestre.
9. **O comando fica na conversa sem abrir turno**, e o fim da execução volta ao agent pela espera da
   [0107](0107-ci-e-workflow-tambem-acordam.md). A resposta de um plugin vai com a mensagem seguinte do usuário, como os avisos da
   [0105](0105-avisos-ao-agent-junto-da-mensagem.md).

### O resto

10. **`changes:read`** dá o diff de uma tarefa. É conteúdo de arquivo, mas só o que a tarefa mudou.
11. **`review_checks` é uma capacidade:** o plugin recebe o diff e devolve achados no formato da ficha da revisão
    ([0089](0089-ficha-da-revisao-e-etapas-finais.md)). Eles aparecem ao revisar e chegam ao agent que revisa. **Informam, e não travam:** quem
    impede um merge continua sendo o `before_merge`.
12. **`pulls:read`** lê os pull requests de um projeto pelo provedor dele, e o de uma tarefa sem a conversa junto.
13. **`services:read` e `services:control` são dois escopos.** Quem os tem vê o nome e o estado. O comando, a pasta, as variáveis, o endereço de
    saúde e o log não saem, nem dentro da mensagem de um erro. Operar vale só para o serviço já cadastrado.
14. **Um plugin preso a certos projetos** alcança tudo isto só neles.

## O que continua de fora

- Responder por uma pessoa: permissões, perguntas e confirmações de workflow.
- O poder do próprio plugin: segredos, tokens, políticas, conexões e instalação pela loja.
- Execução indireta: terminais, e gravar workflows, bots, agendamentos ou serviços.
- Uma capacidade de avisos, pelo motivo da [0081](0081-avisos-modelos-e-eventos-em-plugins.md).
- Uma capacidade de contexto, que acrescente texto ao pedido. Falta um caso real que os comandos e as ferramentas não atendam.

## Alternativas descartadas

- **O comando como prompt pronto:** uma skill já faz isso. O que o comando acrescenta são as etapas, a revisão por outro agent e a confirmação.
- **O comando de plugin como uma ferramenta dele** (`tools/call`): a ferramenta é concedida por preset, para o agent. O comando é do usuário, e a
  concessão de uma não deveria valer para o outro.
- **Abrir um turno pedindo ao agent que rode o workflow:** gastaria um turno, e ele poderia não rodar.
- **Mostrar a configuração do serviço sem os valores das variáveis:** o comando também leva segredos.
- **Conferências que travam o merge:** um plugin fora do ar pararia o trabalho, e o gancho já existe para quem quer isso.

## Consequências

- **Um comando não abre uma conversa:** ele precisa de uma que já começou. Na tela de um chat novo o menu não aparece, e o daemon recusa.
- O manifesto recusa campos desconhecidos: um plugin com `chat_commands`, `review_checks` ou um dos escopos novos não abre numa versão anterior.
  O mesmo vale para um workflow com `command:`.
- O `/av:optimize` sem ganho pede ao agent que desfaça as próprias edições. É uma instrução, e não uma garantia: numa conversa isolada, o
  que sobrar ainda passa pela revisão antes de chegar ao projeto.
- Um passo que abre uma cópia a partir da conversa põe num commit o que estava solto na worktree dela, como já era entre dois passos.
- O plugin com `review_checks` recebe o diff como está, também um segredo esquecido nele: achar um é parte do uso. A aprovação diz isso.
