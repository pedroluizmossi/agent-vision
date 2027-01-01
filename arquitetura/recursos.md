# Escolha da máquina, contas e custos
**MVP 1.** O usuário escolhe o PC e o projeto. O destino decide se há vaga e se o perfil de execução é permitido. No piloto, usar o login padrão já ativo naquele computador. Uma segunda máquina não cria cota adicional na mesma conta.

## Alocação automática proposta para o MVP 4
Primeiro filtrar por permissão, projeto, versão, agente, ferramentas, base, conectividade e orçamento. Excluir quem está pausado, em limite conhecido ou sem capacidade confirmada. Uma continuação de conversa exige a máquina e o perfil originais. Sem candidato válido, deixar em espera com motivo.

| Sinal de exemplo | PC 1 | PC 2 |
|---|---|---|
| Perfil local | Claude A | Claude B |
| Vagas livres / configuradas | 1 de 4 | 2 de 2 |
| RAM disponível / total | 4 de 16 GiB | 8 de 16 GiB |
| CPU disponível | 40% | 75% |
| Nota | 28 | 80 |

Exemplo de nota em escala de 0 a 100, usando frações livres e pesos de 50 para vagas, 30 para RAM e 20 para CPU. PC 2 recebe a preferência. Em empate usar a menor fila e depois o ID. Revalidar e reservar a vaga no destino. Uma recusa por lotação permite nova escolha somente se a tentativa anterior comprovadamente não criou trabalho.

## Telemetria e orçamento
- Amostrar CPU, memória útil sob limites do processo, disco livre da raiz, contagem de tarefas, latência e horário. Proposta inicial de 10 s. Depois de 30 s sem amostra, marcar como desatualizada e suspender decisão automática. Medida ausente é desconhecida.
- Identificar perfil por apelido local. Se o usuário confirmar uma mesma assinatura em dois PCs, associar a um grupo de orçamento. Consolidar a janela mais restritiva conhecida. Não somar percentuais nem alternar contas para contornar limites.
- Somar deltas únicos por origem, geração, tarefa e turno. Uma só fonte de uso por turno. Separar gasto informado, custo estimado e equivalente de assinatura. Exibir cobertura e horário ao lado do total. Painel com 1 de 2 máquinas atualizado mostra total parcial.
- Exemplo ilustrativo de dois turnos: US$ 0,42 informado e US$ 0,18 estimado resultam em US$ 0,60 incluindo estimativa. Equivalência de assinatura de US$ 1,20 fica à parte.
