# 0116. Um preset padrão novo é oferecido uma vez, e só o que mudou é reaplicado

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

Os presets padrão só nasciam num banco novo. Num banco que já existia, um padrão sem preset era lido como apagado e não voltava. Isso protege quem
apagou, mas deixa de fora quem atualiza: o Caçador de bugs, o Testador e o Integrador nunca chegariam a quem já usa o app. O banco não distinguia
"apagado" de "nunca existiu aqui".

O nome do preset é único, e a adoção pelo nome, feita para os bancos de antes da marca `builtin`, trocaria as instruções de um "Testador" criado
pelo usuário.

As definições tinham uma versão só. Mudar o Tech lead reaplicava todas, e quem desligou a worktree do Implementador a veria ligada de novo, sem o
Implementador ter mudado.

## Decisão

1. **Cada definição tem a própria revisão, e o banco guarda a última que cada padrão recebeu** (`builtin_presets_revisions`). Na subida, só o padrão com
   uma revisão maior que a guardada é reaplicado. Os outros ficam como a pessoa deixou.
2. **O mesmo registro diz o que já foi oferecido.** A chave que não está nele é criada e anotada. A que está e não tem preset foi apagada, e não volta nem
   com uma revisão nova.
3. **A revisão é o número da versão em que a definição mudou.** Um banco sem o registro tem só a versão antiga, e todos os padrões dele estão nela: na 3 (a
   do app 0.45), só o Tech lead muda. Na 1 e na 2, também o Revisor e o Investigador, cujos textos mudaram na 3. Um banco sem versão gravada é de antes da
   marca e recebe todos.
4. **A versão antiga continua gravada, e nunca diminui.** É só ela que um app anterior olha. Vendo uma igual ou maior que a dele, ele não toca em nada, e a volta
   ao app novo encontra o registro intacto.
5. **Um preset sem a marca é do usuário.** A adoção pelo nome vale só para o banco que nunca teve uma versão gravada. Os padrões novos não têm nome a adotar.
6. **Nome ocupado, o padrão nasce com outro:** "Testador (padrão)". O do usuário não muda, e o Tech lead cita o padrão pelo id.

## Alternativas descartadas

- **Não criar quando o nome já existe:** a pessoa ficaria sem o padrão, sem saber que ele existe, e o Tech lead não teria a quem delegar.
- **Uma versão só, comparada com a gravada** ("criado na versão 4"): qualquer mudança reaplica as definições de todos.
- **Oferecer na tela, com um clique:** uma pergunta a mais na atualização, para algo que se apaga com um clique.

## Consequências

- Quem atualiza vê os três na lista de agents, no Delegar e no `list_agents`, uma vez.
- Quem usa um preset próprio com o mesmo nome fica com dois parecidos e escolhe qual manter.
- Quem editou o padrão que mudou ainda perde a descrição, as instruções, a autonomia e a worktree dele.
- Mudou uma definição? Suba `VERSION` e ponha o número na revisão dela. Sem isso, os bancos existentes não recebem a mudança. Um padrão novo pede a chave
  em `BUILTIN`, a definição e a arte.
- Voltar de versão não desfaz: o Tech lead fica com o texto mais novo, e os três continuam na lista.
- O arquivo de configuração não leva a marca nem o registro. Importar um preset seu com o nome de um padrão continua atualizando o padrão, como já era
  com os quatro primeiros. Ele fica com a marca, e a próxima revisão desse padrão troca as instruções dele.
