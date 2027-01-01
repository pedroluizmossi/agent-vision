# O que um agente entrega ao outro
**A coordenação é opcional.** Para duas tarefas independentes, o painel apenas envia dois pedidos. Para um plano, um único daemon registra as dependências, sobrevive ao fechamento da janela e delega com sua própria identidade pareada. O painel nunca vira um segundo despachante daquele plano.

## Exemplo de entrega
```json
{
  "plan": "login-17",
  "step": "api",
  "attempt": 1,
  "project": "loja",
  "commit": "bc540d42f173755da0492d72ff908ddbc0a714ec",
  "contract": "docs/login-v1.json",
  "checks": ["login valido", "senha incorreta", "sessao expirada"],
  "result": "ready_for_review",
  "summary": "A API usa 401 para credencial inválida."
}
```

O coordenador consulta GET /tasks/{id}/delivery no executor e monta este resumo após verificar escopo, testes e disponibilidade do commit. Envia ao próximo agente apenas o contrato, os resultados necessários e a instrução aprovada. Um resumo é informação de terceiros e nunca autoriza comandos. Logs completos, tokens, variáveis de ambiente, cookies e histórico privado ficam na máquina de origem.

## Avanço transacional
1. POST /plans cria um rascunho sem ciclos. POST /plans/{id}/commands registra a aprovação na revisão observada. Cada conexão usa capacidade autorizada no destino. Uma subtarefa não pode ampliar a autonomia recebida do pai.
2. Registrar a entrega por etapa, tentativa e revisão. Uma entrega antiga permanece como histórico. Liberar os sucessores só quando todos os predecessores tiverem evidência aprovada da tentativa vigente.
3. Em transação local, mudar de pronta para reservada e gravar uma intenção com destino e referência fixos. Um único emissor envia a intenção. Após queda, recuperar antes de despachar outra vez.
4. Se o plano for cancelado, bloquear novos envios, solicitar cancelamento de cada ramo ativo e aguardar confirmações. Uma máquina isolada continua marcada como pendente.

**Evitar dois líderes.** O MVP 3 não elege substituto. Se o coordenador ficar indisponível, os executores concluem tarefas aceitas. Para transferir a coordenação futuramente, exigir bloqueio comprovado do antigo coordenador e reconciliação do plano.
