# 0119. A outra máquina liga para este daemon, com TLS e um token dela

- **Estado:** aceita para a fase 0 (a ligação); o envio de tarefas é da fase 1
- **Data:** 2027-01-01

## Contexto

O milestone Multi-daemon quer um painel só para agents que rodam em vários computadores (#400). O plano pedia mTLS, com o PC do usuário
abrindo a conexão para cada máquina: cada uma precisaria de uma porta aberta, e no Windows e num container isso custa caro. A alternativa
por SSH depende de um servidor SSH em cada uma. Num teste com o OpenSSH do Windows, o daemon aberto pela sessão morria com ela (corrigido
em `process::spawn_detached`).

O Multica resolve com a direção contrária: cada máquina liga para o servidor e espera trabalho. O pareamento com aprovação que ele começou
foi removido sem nunca ter funcionado, e o token simples ficou.

## Decisão

1. **Quem liga é a máquina.** O daemon **central** é o do usuário, com o app. A **máquina** roda o mesmo `av`, sem tela, e abre uma ligação
   de saída que fica de pé. Ela não abre porta nenhuma. Não há daemon reduzido: a máquina continua dona das tarefas, das conversas e dos
   logins dela.
2. **Uma porta à parte, desligada por padrão.** `AV_MACHINES_ADDR` (vazia: nada muda) liga no central um segundo listener, com TLS e só as
   rotas `/machines/v1/*`. A API local (`AV_ADDR`) continua em loopback e não atende por ele, nem o contrário.
3. **TLS com certificado próprio, conferido pela impressão.** O central gera a chave e o certificado na primeira vez. O convite leva a
   impressão SHA-256 do certificado, e a máquina só aceita esse: sem autoridade certificadora, sem aceitar na primeira vez e sem opção de ignorar.
4. **Convite de uso único.** `av machine invite` no central mostra um texto que vale 10 minutos, com endereço, impressão e código.
   `av machine join <convite>` na máquina troca o código por um token dela. O central guarda só o SHA-256 do código e do token.
   Gerar o convite é o consentimento de um lado, e rodar o `join`, o do outro.
5. **Um token por máquina, e cada um se revoga sem afetar os outros.** `av machine remove` no central apaga o token e fecha a ligação aberta na hora. O token só
   vale em `/machines/v1/*`: nunca é o token mestre, e nenhum dos dois serve no lugar do outro. A máquina recusada para de insistir e diz
   que precisa de um convite novo.
6. **Onde ficam os segredos.** No cofre do sistema, com nome fora da gramática pública, como os dos plugins. Sem chaveiro (Linux sem
   sessão gráfica, container), num arquivo `0600` ao lado do banco, com aviso no log e em `av machine status`. Um chaveiro trancado é erro, e
   não motivo para usar o arquivo.
7. **Identidade e geração.** Cada daemon tem um `machine_id` e uma `generation`. Reiniciar não muda nada. Banco restaurado de um backup troca
   a geração. Pasta de dados copiada para outro computador troca as duas, e a ligação fica suspensa até um convite novo, para duas máquinas não
   responderem pelo mesmo nome. Toda referência a algo de outra máquina é `(machine_id, generation, id local)`.
8. **Perder a ligação não é falha.** O estado vira "sem contato desde". Nada é repetido nem passado a outra máquina por causa disso.

## Protocolo (fase 0)

- `POST /machines/v1/enroll`: `{code, machine_id, generation, name, os, version}` → `{token, central_id, central_name}`. Código errado, vencido ou
  usado: a mesma resposta 403. Tentativas são limitadas.
- `GET /machines/v1/link`: WebSocket, subprotocolo `av.machines.v1`, com `Authorization: Bearer <token>`. Token desconhecido: 401.
- Mensagens em JSON, com `type`. A primeira da máquina é `hello {protocol, version, machine_id, generation, name, os}`; a do central, `welcome
  {protocol, central_id, generation}` ou `refused {code, message}`. `protocol` é um número, e um que o outro lado não conhece é recusado com um
  motivo legível.
- Depois disso, `request {id, method, params}` do central e `response {id, result | error}` da máquina. **Só métodos de uma lista.** Na fase 0 há um,
  `status`: versão, sistema, há quanto tempo está no ar, CLIs instaladas e quantas tarefas há em cada estado. Nenhum prompt, caminho ou conteúdo.
- Tipo ou campo desconhecido é ignorado; método desconhecido responde `unknown_method`. Toda mensagem tem teto de tamanho.
- A cada 15 s há um ping. Sem nada do outro lado por 45 s, a ligação é dada como perdida. A máquina tenta de novo de 1 a 30 s, com variação.
- Uma ligação nova da mesma máquina substitui a anterior.

## Alternativas descartadas

- **mTLS:** pede emitir, renovar e revogar certificados de cada máquina. Entre máquinas do mesmo dono, o token por máquina dentro do TLS dá a
  mesma garantia com menos partes.
- **SSH como ligação:** pede um servidor em cada máquina e amarra a vida do daemon à sessão. Continua útil para instalar.
- **Executor mínimo no lugar do `av`:** worktree, diff, conversa e ferramentas teriam de funcionar à distância.

## Consequências

- O central precisa ser alcançável pelas máquinas: na mesma rede ou por VPN. Com ele desligado, elas terminam o que já receberam.
- Um agent em `full` no central lê o token mestre e, com ele, poderá pedir trabalho às máquinas quando a fase 1 existir.
- Publicar commits entre máquinas fica para a fase 3.
