## Servidor Linux
- Um servidor Linux oferece agora ao iPhone tudo o que um Mac oferece, também enquanto o Mac está desligado: estado do Git, diffs, commit e push, navegar, pré-visualizar, criar e guardar ficheiros, execuções de CI com os respetivos logs, reiniciar e corrigir, todos os agentes instalados no anfitrião em vez de três fixos, e a Software Factory.
- O iPhone avisa quando um agente num servidor Linux terminou, uma ordem de trabalho está à sua espera ou um pipeline falhou, e pede aí as permissões de um agente.
- O Git, o CI e a Software Factory num servidor Linux usam as credenciais do próprio anfitrião (gh, glab ou variáveis de ambiente); nada é obtido do Mac.
- A Software Factory num servidor Linux executa as suas verificações e os comandos dos agentes numa sandbox do bubblewrap. Sem um bubblewrap funcional, fica desativada e o iPhone indica porquê.
- No Linux 6.12 e posteriores, a sandbox bloqueia também ligações a sockets abstratos e sinais para processos fora dela, e mantém ocultos os ficheiros de credenciais criados apenas depois do arranque.

## iPhone
- Os espaços de trabalho de um servidor Linux já não aparecem em duplicado enquanto o Mac os tem abertos.
