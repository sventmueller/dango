## Server Linux
- Un server Linux ora offre all’iPhone tutto ciò che offre un Mac, anche mentre il tuo Mac è spento: stato di Git, diff, commit e push, sfogliare, visualizzare in anteprima, creare e salvare file, esecuzioni CI con i loro log, riavvio e correzione, ogni agente installato sull’host invece di tre fissi, e la Software Factory.
- L’iPhone ti avvisa quando un agente su un server Linux ha finito, un ordine di lavoro ti aspetta o una pipeline non è riuscita, e lì ti chiede i permessi di un agente.
- Git, CI e la Software Factory su un server Linux usano le credenziali proprie dell’host (gh, glab o variabili d’ambiente); dal tuo Mac non viene preso nulla.
- La Software Factory su un server Linux esegue le sue verifiche e i comandi degli agenti in una sandbox bubblewrap. Senza un bubblewrap funzionante resta disattivata, e l’iPhone dice perché.
- Su Linux 6.12 e successivi, la sandbox blocca anche le connessioni ai socket astratti e i segnali ai processi esterni, e tiene nascosti i file di credenziali creati solo dopo l’avvio.

## iPhone
- Gli spazi di lavoro di un server Linux non compaiono più due volte mentre il tuo Mac li ha aperti.
