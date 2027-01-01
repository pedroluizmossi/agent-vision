# Quando a conexão cai
![Perda de resposta, consulta pelo mesmo identificador e reconciliação](../diagramas/tolerancia-falhas.svg)

## Procedimento do cliente
1. Antes do envio, persistir a intenção e uma referência aleatória estável. Em timeout, marcar **resultado desconhecido**. Manter a mesma máquina, geração, projeto e referência. Suspender a opção de reenviar para outro computador.
2. Reconectar com espera de 1, 2, 4 até 30 segundos e variação aleatória. Conferir identidade e permissões. Procurar a referência. Se ausente, repetir o corpo original apenas na mesma geração válida. Uma referência expurgada exige revisão humana.
3. Abrir o fluxo ao vivo, acumular avisos e recuperar alterações a partir do cursor. Aplicar os dados e salvar o próximo cursor na mesma transação. Se reset, buscar fotografia e cursor juntos, substituir a projeção e retomar a leitura. Buscar eventos da conversa após a última sequência persistida.
4. Diante de queda do processo, consultar a tarefa e verificar efeitos Git e processos remanescentes. Uma tarefa sem resultado confiável aguarda revisão. Um cancelamento pendente também precisa de confirmação.

**Regra de segurança.** Repetir transporte é diferente de repetir execução. O registro de intenção evita uma segunda criação local. Nenhum banco pode garantir efeito único de uma CLI que publicou algo antes de cair. Uma nova tentativa em outro PC exige interromper ou isolar o anterior, conferir efeitos e abrir nova tentativa com branch distinta.
