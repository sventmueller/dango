## Editor
- Prettier modifica il tuo testo solo se ha letto l’intero file e ha risposto per intero; altrimenti il testo resta com’era e Dango ti spiega il motivo. La formattazione viene calcolata in background e applicata come un unico passaggio da annullare, e ciò che digiti nel frattempo non viene mai sovrascritto.
- Formattare un file grande e annullare una rinomina su più file occupano molta meno memoria: formattare un file da 6 MB richiede al picco circa un terzo in meno.
- Diagnostica, colori semantici e struttura tengono il passo con la digitazione all’inizio di un file grande, senza spostare ogni segno uno per uno.
- Sostituisci nel progetto e le modifiche dei server di linguaggio su più file cercano i loro file fuori dal thread principale e, prima di applicarle, controllano di nuovo che ogni file sia invariato e che la sua cartella sia ancora attendibile, così puoi continuare a digitare e le modifiche non salvate restano.

## Agenti e terminali
- Mentre un agente trasmette, un terminale scrive e arrivano diagnostiche, la tua digitazione e i tuoi clic hanno la precedenza; gli aggiornamenti in background aspettano al massimo pochi fotogrammi e continuano ad avanzare.
- Editor, pannelli AI e terminali chiusi liberano subito la loro memoria, e le cronologie degli agenti e la modalità copia del terminale non tengono più una seconda copia di ciò che mostrano.

## Docker, Git e Prettier
- Un output troncato o che supera il suo limite conta come errore invece che come successo parziale, e un programma che tiene aperto il suo output viene interrotto alla scadenza.

## Impostazioni
- Un’impostazione modificata ha effetto non appena viene salvata; se il salvataggio non riesce, resta ovunque il valore precedente.

## Dango Server
- I messaggi tra Dango e il server e l’output dei terminali sono limitati per dimensione oltre che per numero, così una connessione lenta non può riempire la memoria, e l’interruzione di una sessione arriva sempre a destinazione.
- Per ogni tipo di richiesta è stabilito esplicitamente se può arrivare dalla rete.

## iPhone
- Alle richieste di permesso delle sessioni Claude si può rispondere dall’iPhone con tutte le opzioni della scheda, ad esempio consentire un comando per l’intera sessione, anche prima che l’agente abbia dato un nome alla sua sessione.
