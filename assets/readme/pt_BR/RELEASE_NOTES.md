## Servidor Linux
- Um servidor Linux agora oferece ao iPhone tudo o que um Mac oferece, também enquanto seu Mac está desligado: estado do Git, diffs, commit e push, navegar, pré-visualizar, criar e salvar arquivos, execuções de CI com seus logs, reiniciar e corrigir, todos os agentes instalados no host em vez de três fixos, e a Software Factory.
- O iPhone avisa você quando um agente em um servidor Linux termina, uma ordem de serviço espera por você ou um pipeline falha, e pede ali as permissões de um agente.
- Git, CI e a Software Factory em um servidor Linux usam as credenciais do próprio host (gh, glab ou variáveis de ambiente); nada é tirado do seu Mac.
- A Software Factory em um servidor Linux executa suas verificações e os comandos dos agentes em um sandbox do bubblewrap. Sem um bubblewrap funcionando, ela fica desativada, e o iPhone diz por quê.
- No Linux 6.12 e posteriores, o sandbox também bloqueia conexões com sockets abstratos e sinais para processos fora dele, e mantém ocultos os arquivos de credenciais criados só depois do início.

## iPhone
- Espaços de trabalho de um servidor Linux não aparecem mais em dobro enquanto seu Mac os tem abertos.
