# Quanto esforço reservar
Estimativa preliminar de engenharia em dias úteis de uma pessoa familiarizada com Rust, React, Tauri e SQLite. Inclui código, revisão, testes e documentação de cada fase. Pressupõe dois equipamentos disponíveis e rede privada já configurada. Exclui contratação de infraestrutura, aprovações externas e certificação.

| Fase | Pacotes de trabalho | Dias | Risco |
|---|---|---|---|
| 0 | Prova de transporte, cofre, empacotamento e escopo | 2 a 4 | Médio |
| 1 | Identidade e TLS 3 a 5, comandos e deduplicação 3 a 5, tela e testes 3 a 6 | 9 a 16 | Alto |
| 2 | Eventos 3 a 5, cache e histórico 3 a 5, testes de retomada 2 a 4 | 8 a 14 | Alto |
| 3 | Grafo e emissor 5 a 9, integração Git 4 a 8, validação e telas 4 a 6 | 13 a 23 | Alto |
| 4 | Métricas 3 a 5, seleção e orçamento 3 a 6, testes 2 a 4 | 8 a 15 | Médio |
| 5 | Reconciliação 4 a 7, interrupções e invariantes 3 a 6, interface 2 a 4 | 9 a 17 | Alto |
| 6 | Descoberta e administração 3 a 6, carga e distribuição 3 a 6 | 6 a 12 | Médio |

## Pontos de decisão
- **Piloto com dois PCs, fases 0 e 1** · 11 a 20 dias. A tela consulta o estado por HTTP. Eventos ao vivo chegam depois.
- **Leitura ao vivo, até a fase 2** · 19 a 34 dias acumulados.
- **Coordenação entre PCs, até a fase 3** · 32 a 57 dias acumulados.
- **Escopo inteiro** · 55 a 101 dias, aproximadamente 11 a 20 semanas de cinco dias sem interrupções.

A faixa inicial de 2 a 4 dias cobre uma prova local de conectividade. Uma versão que execute comandos remotos precisa ainda de confiança entre pares, escopo por projeto, reconciliação e testes. Reestimar após provar o cofre no Windows e Linux e medir o esforço de alterar as chaves do cache sem quebrar a abertura local.
