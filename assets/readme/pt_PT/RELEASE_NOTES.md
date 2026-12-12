## Dango Server
- Os terminais, as sessões de agente, a Software Factory e a ligação ao iPhone são agora executados no Dango Server, uma aplicação em segundo plano com o seu próprio ícone na barra de menus. Fechar o Dango já não os termina: abra novamente o Dango e os mesmos terminais e threads continuam. O servidor é encerrado a partir do seu ícone na barra de menus, e pergunta primeiro enquanto houver agentes, terminais com agentes ou ordens de trabalho em execução.
- A nova página de definições “Servidor” mostra desde quando o servidor está em execução, a sua versão e os Mac e iPhone ligados, e oferece iniciar ao iniciar sessão, reiniciar, encerrar e o log.
- Outros dispositivos ligam-se diretamente pela rede, por exemplo através do Tailscale ou de um túnel ssh, depois de os emparelhar uma vez com um código de seis dígitos; cada ligação é cifrada, e cada dispositivo emparelhado pode ser removido.
- Os programas do terminal são agora executados sob o “Dango Server”, pelo que o macOS volta a pedir as permissões que concedeu ao Dango.

## Espaços de trabalho remotos
- Num anfitrião com o servidor do Dango instalado, os terminais e os agentes são executados no próprio anfitrião: continuam quando a ligação cai e voltam a estar lá quando se volta a ligar. O Dango liga-se diretamente pela rede quando pode e, caso contrário, por ssh.
- Um servidor Linux aparece no iPhone através do iCloud mesmo enquanto o Mac está desligado; o Mac emparelha-o por si próprio da próxima vez que se ligar.
- Num anfitrião Linux sem o servidor, o Dango propõe instalá-lo com um clique: traz o servidor para x86_64 e arm64, inicia-o com o systemd ao iniciar sessão e mantém-no na versão do Dango. “Servidor do Dango…” no menu do espaço de trabalho instala-o ou remove-o.

## iPhone
- Os agentes e os terminais continuam visíveis e é possível responder-lhes enquanto o Dango está fechado no Mac, e “Nova thread de IA” inicia a sessão no servidor.
- Os servidores diretos são agora configurados nas definições da aplicação em vez de através de um botão próprio na lista.

## Mac
- A janela de definições cresce e encolhe com o tamanho do texto da interface, e a sua linha chama-se agora “Interface”.
- As atualizações transferem apenas o que mudou desde uma das três últimas versões, e a imagem de disco é mais pequena.
- Mudar de espaço de trabalho em ecrã completo já não deixa a janela congelada atrás de uma imagem estática.
- O item de contas na barra de ferramentas mostra uma pessoa em vez do indicador de cinco horas.
- A pasta de logs guarda cada relatório de diagnóstico em app.log.
