# Componentes e fronteiras em Rust
![Aplicativo React, transporte nativo, interface do daemon, núcleo e armazenamento](../diagramas/daemons.svg)

## Mudanças propostas por camada
| Área | Responsabilidade e restrição |
|---|---|
| app/src/lib/daemon/ | Manter TanStack Query como cache de apresentação. Criar chaves [origem, geração, recurso, id]. Parametrizar hooks e invalidações. Preservar abertura antecipada local. |
| app/src-tauri/src/fleet/ | Novo registro de pares, cofre do sistema, cliente TLS, reconexão e caixa de saída local. Comandos tipados recebem identificador de par. Recusar URL livre, cabeçalhos ou caminhos vindos da página. |
| crates/daemon/src/fleet/ | Novo listener opcional com roteador exclusivo. Traduzir mensagens tipadas em chamadas ao Manager. Verificar projeto e política também em cada evento enviado. |
| crates/core/src/manager/ | Preservar execução, limites, isolamento e cancelamento locais. Inserir reserva idempotente na transação de criação. O core continua sem rede. |
| crates/core/src/store/ | Persistir vínculo, concessão, registro de pedido e cursores de projeção. Separar tabelas do coordenador por plano. Migrar com cópia prévia. |

**Compatibilidade.** A CLI av, a interface web em desenvolvimento e o cliente local seguem o contrato atual. A primeira experiência remota é no desktop Tauri. Tipos de domínio compartilhados seguem ts-rs e cargo bindings. Autorização e rede ficam no daemon. Adaptadores de plataforma permanecem em process, paths e shell.
