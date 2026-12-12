## Dango Server
- Terminais, sessões de agente, a Software Factory e a conexão com o iPhone agora rodam no Dango Server, um app em segundo plano com seu próprio ícone na barra de menus. Fechar o Dango não os encerra mais: abra o Dango de novo e os mesmos terminais e threads continuam. Você encerra o servidor pelo ícone dele na barra de menus, e ele pergunta antes enquanto houver agentes, terminais com agentes ou ordens de serviço em execução.
- A nova página de ajustes “Servidor” mostra desde quando o servidor está rodando, sua versão e os Macs e iPhones conectados, e oferece iniciar no login, reiniciar, encerrar e o log.
- Outros dispositivos se conectam diretamente pela rede, por exemplo via Tailscale ou um túnel ssh, depois que você os emparelhou uma vez com um código de seis dígitos; toda conexão é criptografada, e cada dispositivo emparelhado pode ser removido.
- Os programas do terminal agora rodam sob o “Dango Server”, então o macOS pede mais uma vez as permissões que você concedeu ao Dango.

## Espaços de Trabalho Remotos
- Em um host com o servidor do Dango instalado, terminais e agentes rodam no próprio host: eles continuam quando a conexão cai e estão lá de novo quando você se reconecta. O Dango se conecta diretamente pela rede quando pode e, se não, por ssh.
- Um servidor Linux aparece no iPhone pelo iCloud mesmo enquanto seu Mac está desligado; o Mac o emparelha sozinho na próxima vez que se conectar.
- Em um host Linux sem o servidor, o Dango oferece instalá-lo com um clique: ele traz o servidor para x86_64 e arm64, inicia-o com systemd no login e o mantém na versão do Dango. “Servidor do Dango…” no menu do espaço de trabalho o instala ou remove.

## iPhone
- Agentes e terminais continuam visíveis e podem ser respondidos enquanto o Dango está fechado no Mac, e “Nova Thread de IA” inicia a sessão no servidor.
- Servidores diretos agora são configurados nos ajustes do app em vez de por um botão separado na lista.

## Mac
- A janela de ajustes cresce e diminui com o tamanho do texto da interface, e sua linha agora se chama “Interface”.
- As atualizações baixam apenas o que mudou desde uma das três últimas versões, e a imagem de disco ficou menor.
- Trocar de espaço de trabalho em tela cheia não deixa mais a janela congelada atrás de uma imagem estática.
- O item de contas na barra de ferramentas mostra uma pessoa em vez do medidor de cinco horas.
- A pasta de logs guarda cada relatório de diagnóstico em app.log.
