# Verificação do pacote

**Escopo.** A revisão 1 é um estudo independente. O código-fonte do Agent Vision foi consultado pelo GitHub na revisão indicada em arquitetura/diagnostico.md. Este pacote não contém credenciais, instaladores ou serviços que se conectem aos computadores.

| Material | Verificação feita |
|---|---|
| Estudo interativo | Navegação em 22 capítulos, visualização ampliada de SVGs e carregamento do protótipo incorporado. |
| Simulador | As 14 vistas foram abertas no Chromium em larguras de 390 e 1360 pixels. Conferidas criação e interrupção de tarefa, adesão de máquina fictícia e revogação. |
| Cenários | Dois PCs independentes com queda de rede, plano conjunto de cinco etapas com dois PCs e plano de sete etapas com três PCs. Conferidas espera de dependências, retorno de rede e retomada após desligamento do coordenador. |
| Contratos | Validação estrutural OpenAPI 3.1 e dos exemplos JSON de pedidos, resposta e eventos. |
| SQLite | Criação das tabelas em memória, verificação de integridade, referência duplicada, caracteres não aceitos, vínculo ausente e exclusão com marcador. |
| PDF | Contagem de 26 páginas, extração de texto, renderização e revisão visual. |

Para estudar, abra index.html no navegador. Para alterar o conteúdo original, use os arquivos Markdown e SVG. O HTML principal e o PDF são cópias consolidadas. Alterar os arquivos separados não atualiza essas cópias automaticamente.

A validação não inclui execução de CLIs, rede entre máquinas físicas, instalação de certificados, testes de carga, auditoria de segurança ou migração de dados reais. A matriz de planejamento/testes.md descreve o que verificar quando existir uma implementação.
