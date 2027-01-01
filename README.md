# Dois computadores, um painel
**Agent Vision · Estudo de arquitetura multi-daemon · Revisão 1**  
Proposta para discussão. Cada PC executa sua própria CLI, conserva a conversa e controla os seus arquivos. O painel escolhe o destino e consulta o resultado. A primeira versão precisa funcionar com dois computadores sem exigir um servidor central.

## Por onde começar
1. Abra [o estudo interativo](index.html) no navegador. O conteúdo e a simulação funcionam offline. O PDF [Arquitetura completa](arquitetura-completa.pdf) reúne os capítulos para leitura e impressão.
2. No [protótipo](prototipo/index.html), avance uma etapa, interrompa a rede do PC 2 e continue o trabalho do PC 1. Reconecte o PC 2 para ver a diferença entre perder contato e perder a tarefa. Escolha **Coordenar 2 PCs** e avance cinco turnos para ver um plano conjunto. Com três máquinas, desligue o coordenador.
3. Para avaliar uma implementação, leia o diagnóstico, as decisões, os [contratos](especificacoes/README.md) e a [matriz de testes](planejamento/testes.md). Os documentos originais estão em Markdown e os diagramas em SVG editável.

## Resultado esperado do primeiro piloto
| Decisão | Proposta |
|---|---|
| Ambiente | Desktop no PC 1 e um daemon ativo em cada PC. Rede privada administrada pelo usuário. |
| Operação | Escolher explicitamente uma máquina e um projeto autorizado. Ver execução, retomar a exibição e solicitar cancelamento. |
| Dados | Cada daemon grava somente em seu SQLite. O painel conserva referências e cursores separados. |
| Fronteira | A API local continua em loopback. Acesso remoto opcional por interface restrita e autenticada. |
| Fora do piloto | Reatribuição automática, cópia de sessão, diretório compartilhado e controle remoto de terminais. |

## Como interpretar
**Atual** identifica comportamento encontrado na revisão estudada. **Proposta** indica mudanças futuras. As telas, os custos e as medições são exemplos. A simulação inclui recursos de fases posteriores. Nenhum daemon real é contatado. O esquema SQL é um modelo de estudo para bancos vazios. Os links de código apontam para o commit analisado e dependem de acesso ao GitHub.
