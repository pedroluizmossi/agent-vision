# O que um computador pode pedir
**Modelo de confiança.** Apenas máquinas administradas pelo mesmo responsável ou por uma equipe mutuamente confiável. Dar poder de executar tarefas pode equivaler a conceder execução de código com o acesso da conta do daemon. mTLS autentica o canal. O sistema operacional ainda precisa limitar o processo.

| Ação | Observador | Operador | Administrador local |
|---|---|---|---|
| Ver estado autorizado | Sim | Sim | Sim |
| Ler eventos saneados | Com permissão | Com permissão | Sim |
| Enviar ou cancelar | Não | Só projetos e tarefas concedidos | Sim |
| Executar com full | Não | Só se liberado expressamente | Conforme política local |
| Histórico completo, PTY, cofre, cadastro de raiz | Não | Não | Apenas pela interface local |
| Parear, revogar ou publicar política | Não | Não | Sim |

## Controles no destino
- Ouvir somente na interface privada aprovada, autenticar por certificado e conferir validade e concessão a cada pedido. Verificar também assinatura de canal, destino, projeto, tarefa e dono em listas, snapshots, buscas, eventos e cancelamentos. Erro de objeto fora do escopo equivale a ausente.
- Manter read_only e full como modos existentes. Exigir escolha explícita no contrato remoto. Para um piloto começar com read_only. Antes de habilitar escrita, usar usuário ou VM dedicada, diretórios descartáveis, mínimo de credenciais, limites e rede restrita. Worktree organiza código, sem isolar o sistema.
- Um agente com acesso à conta do operador pode ler outros arquivos. Separar identidade de serviço, chave do canal e material do usuário. Se o sistema não garantir separação adequada ao risco, restringir o piloto a uma máquina de teste.
- Registrar data, par, projeto, operação, decisão, referência e revisão, sem corpo, segredo ou caminho privado. Proposta de 30 dias para auditoria local com acesso restrito. Definir retenção conforme a equipe.

## Perda de um computador
Revogar o par em cada destino. Fechar streams, invalidar convites e negar pedidos mesmo com certificado ainda válido. Inspecionar e interromper tarefas ativas se necessário. A revogação não apaga material já copiado. Rotacionar credenciais expostas e emitir novo par. Renovar certificados antes do vencimento mediante autorização válida e nova prova de posse.
