## Servidor
- O servidor agora mantém as abas de agente e de terminal dos espaços de trabalho que executa. Uma aba aberta no Mac ou no iPhone é a mesma aba em todo lugar, também para espaços de trabalho em servidores remotos, e uma aba em uma pasta em que você ainda não confia aparece bloqueada até você confiar nela.
- O Mac e o iPhone continuam com o servidor durante mudanças de rede, reinícios e reconexões: um prompt é enviado uma única vez, nenhuma atualização se perde e, quando não fica claro se uma mensagem chegou, o app avisa em vez de enviá-la de novo.

## iPhone
- O iPhone lê as abas do servidor, então um thread aberto no Mac aparece na hora.

## Por dentro
- O app chama o sistema por meio de interfaces verificadas em mais lugares, e o CloudKit e a Acessibilidade por meio de vinculações revisadas.

## Agentes
- Verificado com Claude Code 2.1.352, Codex 0.179.0 e OpenCode 2.6.3.
