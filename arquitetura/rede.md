# Pareamento em uma rede privada
![Sequência numerada de instalação, verificação, autorização e revogação](../diagramas/rede.svg)

## Primeiro vínculo
1. O operador habilita no PC 2 um serviço exclusivo na interface privada escolhida. Restringe o firewall ao PC 1. A API local em 127.0.0.1:7317 não muda. A descoberta inicial usa endereço manual ou DNS privado.
2. O PC 2 mostra um convite local de uso único com endereço, identidade, impressão digital do servidor, segredo aleatório de 256 bits e validade de cinco minutos. O usuário transfere o convite por canal confiável. O cliente confere o certificado fixado antes de enviar o segredo.
3. Em uma rota de adesão separada, restrita à janela de convite, o PC 1 apresenta prova de posse da chave gerada localmente. Comparar a impressão da chave do cliente nas duas telas. O PC 2 exige confirmação local dos projetos, ações e validade.
4. Consumir o convite atomicamente. A autoridade local do destino assina o certificado do cliente. Só o par aprovado acessa a interface normal por mTLS. Guardar chaves no cofre do sistema e política no destino. Limitar tentativas e invalidar convites encerrados.

## Evolução
Tailscale é uma opção de conectividade. WireGuard administrado ou LAN privada também servem. mDNS só anuncia presença opcional em rede confiável. Não publicar nomes de projetos ou segredos. Redes sem rota ficam indisponíveis. Não abrir automaticamente portas no roteador. Cada sentido de delegação exige permissão própria.
