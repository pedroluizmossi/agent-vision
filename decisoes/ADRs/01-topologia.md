# Decisões de arquitetura · 01 a 06
**Situação de todas as decisões** · Propostas locais deste estudo. A numeração é independente dos ADRs do repositório.

## 01 · Topologia
Um serviço central simplifica busca e auditoria, mas cria uma dependência de disponibilidade. Uma malha completa multiplica relações de confiança. Escolher painel com conexões diretas e daemons independentes. Para dez máquinas e dois painéis são até vinte vínculos de painel. Só adicionar vínculos entre daemons que realmente delegam tarefas.

## 02 · Coordenação
Coordenar no desktop funciona enquanto a janela está aberta. Eleger um líder requer consenso e tratamento de partições. Indicar um dono persistente por plano a partir da fase 3. Aceitar pausa de novas etapas durante falhas. Rever se houver requisito de alta disponibilidade mensurável.

## 03 · Transporte
REST facilita diagnóstico e repetição de operações. WebSocket reduz latência, mas precisa de recuperação. gRPC exigiria novos clientes e ferramentas. Escolher operações REST, avisos WSS e leitura durável. Revisitar gRPC se medições mostrarem gargalos de serialização.

## 04 · Conectividade
Usar LAN privada ou túnel com controle de acesso. Tailscale tende a reduzir esforço operacional e adiciona dependência de um serviço de coordenação. WireGuard dá mais controle e exige administração de rotas e chaves. Conexão pública direta amplia a superfície de exposição e fica fora do piloto.

## 05 · Descoberta
Começar por endereço manual e convite. É previsível em sub-redes diferentes. mDNS facilita uso local, mas tem alcance limitado e anuncia presença. Torná-lo opcional na fase 6. A descoberta nunca concede acesso.

## 06 · Identidade
Um token portador é simples de distribuir, mas copiá-lo transfere o privilégio. Evitar compartilhar o mestre. Usar certificados por par com mTLS, escopo local e revogação no servidor. O custo adicional é administrar validade, renovação e perda do cofre. Fazer prova técnica em Linux e Windows antes do piloto.
