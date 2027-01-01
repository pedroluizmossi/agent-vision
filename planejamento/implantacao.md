# Implantação, atualização e retorno
**Roteiro para uma versão futura.** As opções de pareamento ainda seriam implementadas. Usar uma cópia de teste do projeto antes de autorizar a máquina de trabalho.

## 1 · Preparar o piloto
1. Inventariar versões, sistema, Git, CLI e perfil local em cada máquina. Executar uma tarefa local pequena em cada uma. Parar se o login ou o clone não estiver disponível.
2. Com os processos parados ou com a API de backup do SQLite, criar uma cópia consistente. Restaurar em ambiente isolado com a rede desligada e conferir contagens. Proteger permissões de arquivos e chaves.
3. Instalar a versão piloto com recurso desligado. Verificar funcionamento local e fechamento da janela. Preparar rede privada e firewall. Ativar a interface restrita apenas no PC 2.
4. Parear o PC 1 por convite, comparar as identidades e autorizar um projeto descartável. Iniciar com leitura. Validar a recusa de outro projeto e a revogação antes de permitir execução.
5. Autorizar um pedido read_only, verificar a origem, interromper a rede e retomar. Confirmar a existência de só uma tarefa. Para editar, liberar full apenas depois de validar o isolamento do usuário e um fluxo de revisão.

## 2 · Atualização gradual
Manter uma máquina estável como referência. Pausar novos despachos para o destino em atualização, concluir ou registrar os pendentes, fazer backup e atualizar o executor de teste. Conferir major, capacidades, geração e tarefas conhecidas. Atualizar o painel compatível e repetir nos demais. Registrar versão e decisão por máquina.

## 3 · Reverter
Em caso de exposição, duplicação ou corrupção, bloquear novos despachos e fechar o listener. Revogar vínculos afetados. Levantar processos ativos localmente e decidir se devem terminar. Exportar a trilha e comparar efeitos Git antes de repetir qualquer ação.

Desligar a função remota e validar o modo local. Só retornar ao binário anterior se ele aceitar o esquema atual. Caso contrário, preservar uma cópia do estado recente e restaurar o backup consistente em ambiente isolado. Mudanças posteriores ao backup precisam de conciliação manual. Gerar nova identidade de banco, invalidar cursores, refazer vínculos e repetir os testes de leitura antes de liberar envios.
