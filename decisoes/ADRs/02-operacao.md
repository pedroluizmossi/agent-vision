# Decisões de arquitetura · 07 a 12
## 07 · Estado
Replicar SQLite exigiria ordem global de escritas, resolução de conflito e transporte de material privado. Operar com bancos independentes e projeções de leitura. Aceitar que uma pesquisa global possa ficar parcial. Um índice central futuro só faria sentido com requisito explícito de busca offline.

## 08 · Código
Git preserva autoria e permite testar SHAs isolados. Uma pasta de rede compartilha índices, dependências e falhas. A cópia automática de diretórios cria conflitos com arquivos locais. Usar clones por máquina, worktrees por tarefa e revisão por SHA. Projetos sem Git ficam restritos a tarefas independentes.

## 09 · Distribuição
A escolha manual facilita reproduzir falhas. Regras fixas atendem afinidade de sistema e ferramentas. A pontuação dinâmica precisa de telemetria confiável. Usar seleção explícita primeiro. Depois, combinar filtros obrigatórios, pontuação e reserva local com motivo visível. Permitir fixar a máquina.

## 10 · Contexto
Replicar conversas completas facilita continuidade aparente, porém transfere segredos e pode carregar instruções indevidas. Preferir contratos versionados, resumos validados e artefatos com SHA. Exigir confirmação para entregar trechos adicionais. Conservar a sessão original na máquina proprietária.

## 11 · Falhas
Reatribuição imediata reduz espera e pode duplicar efeitos. A retomada no mesmo destino com referência estável preserva a identidade. Em dúvida, aguardar reconciliação ou intervenção. Considerar transferência automática só para etapas declaradas repetíveis e com bloqueio verificável do executor anterior.

## 12 · Versões
Atualização simultânea simplifica o suporte, mas torna uma máquina desligada um obstáculo. Permitir versões independentes com major do protocolo, capacidades e migrações aditivas. Bloquear somente canais incompatíveis e manter o uso local. Revisar a política se manter duas versões elevar o custo de teste.

## Critérios que podem mudar a proposta
Se todas as máquinas forem administradas por equipes diferentes, adotar isolamento operacional mais forte antes de autorizar escrita. Se o painel precisar funcionar sem conexão aos executores, definir explicitamente quais dados podem ser replicados e como expirar as cópias.
