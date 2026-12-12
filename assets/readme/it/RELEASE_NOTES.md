## Dango Server
- I terminali, le sessioni degli agenti, la Software Factory e il collegamento con l’iPhone ora girano in Dango Server, un’app in background con la sua icona nella barra dei menu. Chiudere Dango non li termina più: riapri Dango e gli stessi terminali e thread continuano. Esci dal server dalla sua icona nella barra dei menu, e prima chiede conferma finché sono in esecuzione agenti, terminali con agenti od ordini di lavoro.
- La nuova pagina delle impostazioni “Server” mostra da quando il server è in esecuzione, la sua versione e i Mac e gli iPhone connessi, e offre l’avvio al login, il riavvio, l’uscita e il log.
- Gli altri dispositivi si connettono direttamente via rete, per esempio tramite Tailscale o un tunnel ssh, dopo che li hai abbinati una volta con un codice di sei cifre; ogni connessione è cifrata, e ogni dispositivo abbinato si può rimuovere.
- I programmi del terminale ora girano sotto “Dango Server”, quindi macOS chiede di nuovo i permessi che avevi concesso a Dango.

## Spazi di lavoro remoti
- Su un host con il server di Dango installato, terminali e agenti girano sull’host stesso: continuano quando la connessione cade e ci sono di nuovo quando ti riconnetti. Dango si connette direttamente via rete quando può, altrimenti tramite ssh.
- Un server Linux compare sull’iPhone tramite iCloud anche quando il tuo Mac è spento; il Mac lo abbina da solo la prossima volta che si connette.
- Su un host Linux senza il server, Dango propone di installarlo con un clic: porta con sé il server per x86_64 e arm64, lo avvia con systemd al login e lo mantiene alla versione di Dango. “Server di Dango…” nel menu dello spazio di lavoro lo installa o lo rimuove.

## iPhone
- Agenti e terminali restano visibili e puoi rispondere mentre Dango è chiuso sul Mac, e “Nuovo thread AI” avvia la sessione sul server.
- I server diretti ora si configurano nelle impostazioni dell’app invece che con un pulsante a parte nell’elenco.

## Mac
- La finestra delle impostazioni si ingrandisce e si rimpicciolisce con la dimensione del testo dell’interfaccia, e la sua riga ora si chiama “Interfaccia”.
- Gli aggiornamenti scaricano solo ciò che è cambiato da una delle ultime tre versioni, e l’immagine disco è più piccola.
- Passare da uno spazio di lavoro all’altro a tutto schermo non lascia più la finestra bloccata dietro un’immagine fissa.
- L’elemento degli account nella barra strumenti mostra una persona invece dell’indicatore delle cinque ore.
- La cartella dei log conserva ogni rapporto di diagnostica in app.log.
