## Terminale
- Ridimensionare una finestra mentre un terminale è scorso indietro nella sua cronologia non fa più chiudere Dango in modo anomalo.
- Un programma che copia più di 64 KB negli appunti non vi lascia più una parte troncata; Dango ignora l’intera richiesta.
- È stato corretto un raro caso in cui un terminale mostrava brevemente una schermata precedente dopo lo scorrimento o il ridimensionamento.

## Pannello AI
- L’accesso a Codex, o a un server MCP tramite Codex, ora indica se è riuscito, e una finestra di dialogo aperta mostra il nuovo stato.

## Git
- Dango legge il file `.git` di un repository esattamente come Git, al massimo 1 MiB e mai attraverso un collegamento, così un repository preparato non può più fargli leggere gigabyte o il file a cui punta il collegamento.
