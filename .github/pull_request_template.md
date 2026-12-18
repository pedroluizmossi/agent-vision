<!--
Título sugerido: fix(daemon): impede que uma tarefa cancelada volte a executar
Exemplos preenchidos em docs/contribuir/pull-requests.md.
Remova as linhas e seções que não se aplicam. Em PRs pequenos, mantenha só Resumo e Validação.
-->

## Resumo

<!-- Abra com quem é afetado, o problema e o resultado da mudança. Se a atualização exige ação, diga qual aqui. -->

<!-- Use "Closes #123" para resolver a issue no merge ou "Relacionado a #123" para apenas vinculá-la. -->

## Mudança de comportamento

| Cenário | Antes | Depois |
| --- | --- | --- |
| | | |

<!-- Para UI, inclua capturas comparáveis. Para CLI ou API, mostre uma chamada e o resultado. O exemplo pode substituir a tabela. -->

## Para quem vai revisar

- **Decisão principal** — <!-- Qual restrição levou a esta solução? Que alternativa foi descartada e por quê? -->
- **Ponto de atenção** — <!-- Onde uma regressão seria mais difícil de detectar? Vincule o trecho do diff, teste ou ADR. -->
- **Fora do escopo** — <!-- Qual caso próximo continua sem solução? Vincule o acompanhamento, se houver. -->

## Compatibilidade e atualização

<!-- Descreva o efeito em bancos existentes, tarefas em andamento, clientes antigos ou permissões.
Se houver quebra, detalhe quem precisa agir, como migrar e se é seguro voltar à versão anterior. -->

## Validação

| Ambiente | Comando ou cenário executado | Resultado observado |
| --- | --- | --- |
| | | |

**Cobertura pendente** — <!-- O que ficou sem teste, foi simulado ou depende do CI? -->

### Como reproduzir

1. <!-- Prepare o estado inicial mínimo. -->
2. <!-- Execute a ação que expõe a mudança. -->
3. <!-- Confira o resultado esperado e o sinal de regressão. -->

## Checklist do autor

<!-- Mantenha só os itens aplicáveis. Marque apenas o que conferiu. -->
- [ ] Conferi o diff contra a branch de destino e removi alterações sem relação com o PR.
- [ ] Incluí um teste que detecta a regressão ou expliquei a lacuna na validação.
- [ ] Atualizei a documentação do comportamento visível e as referências afetadas.
- [ ] Conferi textos em português e inglês, acessibilidade e temas nas mudanças de interface.
- [ ] Regenerei os tipos com `cargo bindings` ou o catálogo com `python3 scripts/plugin-catalog.py`, conforme a mudança.
