## Terminal
- Redimensionar una finestra mentre un terminal està desplaçat enrere a l’historial ja no fa que el Dango es tanqui de manera inesperada.
- Un programa que envia més de 64 KB al porta-retalls ja no hi deixa una part tallada; el Dango ignora tota la sol·licitud.
- S’ha corregit un cas poc freqüent en què un terminal mostrava breument una pantalla anterior després de desplaçar-se o redimensionar-se.

## Pestanya d’IA
- Iniciar la sessió a Codex, o a un servidor MCP a través de Codex, ara indica si ha funcionat, i un diàleg obert mostra el nou estat.

## Git
- El Dango llegeix el fitxer `.git` d’un repositori exactament com ho fa Git, com a màxim 1 MiB i mai a través d’un enllaç, de manera que un repositori preparat ja no pot fer que el Dango llegeixi gigabytes ni el fitxer al qual apunta l’enllaç.
