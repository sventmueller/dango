## Servidor
- O servidor mantém agora os separadores de agente e de terminal dos espaços de trabalho que executa. Um separador aberto no Mac ou no iPhone é o mesmo separador em todo o lado, também para espaços de trabalho em servidores remotos, e um separador numa pasta em que ainda não confia aparece bloqueado até confiar nela.
- O Mac e o iPhone mantêm-se ligados ao servidor durante mudanças de rede, reinícios e novas ligações: um prompt é enviado uma única vez, nenhuma atualização se perde e, quando não fica claro se uma mensagem chegou, a aplicação indica-o em vez de a enviar novamente.

## iPhone
- O iPhone lê os separadores a partir do servidor, pelo que um thread aberto no Mac aparece de imediato.

## Nos bastidores
- A aplicação chama o sistema através de interfaces verificadas em mais pontos, e o CloudKit e a Acessibilidade através de ligações revistas.

## Agentes
- Verificado com o Claude Code 2.1.352, o Codex 0.179.0 e o OpenCode 2.6.3.
