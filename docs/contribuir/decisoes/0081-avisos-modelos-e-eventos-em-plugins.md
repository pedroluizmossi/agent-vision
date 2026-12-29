# 0081. Webhook e benchmarks como plugins, e plugins que disparam bots

- **Estado:** aceita e implementada (completa a [0071](0071-provedores-por-capacidade.md) e a [0034](0034-bots-genericos-vinculos-e-agendamentos.md))
- **Data:** 2026-12-29

## Contexto

Depois da 0071, dois serviços de fora continuavam escritos no daemon: o webhook de fim de tarefa e os benchmarks do Artificial
Analysis. O diálogo de conexões tinha o GitHub e o Azure DevOps numa lista fixa. E um plugin podia mostrar e fazer coisas, mas não
começar nada: os gatilhos dos bots eram cinco, todos do core.

## Decisão

1. **O webhook é um plugin oficial, e segue o feed como qualquer outro.** Ele recebe `changes`, lê a tarefa pela API e decide o que avisar. Não
   há uma capacidade "avisos" no core: quem quiser avisar em outro canal escreve um plugin igual a este.
   - O texto da tarefa sai de `GET /api/tasks/{id}/brief`, porque tirar os painéis de uma resposta é regra do core.
   - O envio (`server/post`) é só dos oficiais: aceita `http://` e a rede local, que o `http/request` recusa de propósito.
   - `changes` ganhou a confirmação parcial (`confirmed`). Um serviço lento não termina o lote no prazo, e repeti-lo inteiro
     mandaria os avisos de novo.
2. **Benchmarks são a capacidade `models`.** O core conhece índices e preços, e não de quem são. Uma fonte por vez, sem misturar preços.
   A chave de um oficial fica no chaveiro, e o daemon a põe no pedido (`Auth::Key`), como já faz com o login do `gh`.
3. **O plugin declara os eventos dele, e o usuário liga cada um a um bot.** `triggers/fire` só diz o que aconteceu. O pedido, o projeto e a
   autonomia são do bot, e valem o teto por hora e a regra de uma execução por acontecimento. Por isso não pede escopo: sem um bot que tenha
   escolhido o evento, nada roda.
4. **O plugin sugere conexões** (`contributes.connections`), e o diálogo começa preenchido. Um de fora não sugere comando, porque ele rodaria
   fora do sandbox.
5. **O esquema das configurações ganha `projects` e `labels`**, para um filtro por projeto não precisar de tela própria.

## Consequências

- `/api/webhook` deixa de existir: a configuração é a do plugin. A antiga passa para ele na primeira subida, e as pastas dos projetos viram
  ids. A pasta que não é mais de um projeto continua na lista, senão um filtro de um projeto só passaria a valer para todos.
- Um bot com gatilho de plugin não abre numa versão anterior a esta. A cópia do banco ([0077](0077-copia-do-banco-ao-trocar-de-versao.md)) cobre a volta.
- O manifesto recusa campos desconhecidos: um plugin que use `triggers`, `connections` ou os tipos novos não abre numa versão anterior.
- Entre o envio do webhook e a confirmação do lote, uma queda do daemon pode repetir um aviso. Antes, o cursor era gravado a cada um.

## Alternativas

- **Uma capacidade `notify`**, com o core decidindo quando avisar. O core teria os filtros de cada canal, e dois canais com filtros
  diferentes não caberiam numa configuração só.
- **O plugin abrir a tarefa com `tasks:write`.** Já dá para fazer, mas ele escolheria o pedido e a autonomia, e o usuário aprovaria tudo de
  uma vez ao ligar.
- **Traduzir a ação dos gatilhos para uma versão antiga ignorar o novo.** O gatilho sumiria sem aviso ao salvar o bot.
