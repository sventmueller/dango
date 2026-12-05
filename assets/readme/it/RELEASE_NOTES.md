## Editor
- I file molto grandi si aprono con molta meno memoria: un file da 100 MB ora occupa circa 300 MB invece di oltre 540 MB.
- I file con più di circa 600.000 righe mostrano tutte le loro righe; finora l’editor restava vuoto più in basso e un salto alla fine non mostrava nulla.
- Scrivere in un file lungo con un server di linguaggio non va più a scatti: l’editor ricolora lo schermo solo quando la diagnostica del server cambia davvero, non dopo ogni battuta.
- Ogni battuta costa meno, anche con molta diagnostica a fine riga.
- In un file Python la compressione dei blocchi funziona subito dopo l’apertura, in base al rientro, finché la struttura del file non è stata letta.

## Agenti
- Fermare una sessione di Claude che non sta lavorando a nulla non segnala più un errore.
