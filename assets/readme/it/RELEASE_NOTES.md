## Editor
- Il testo digitato mentre un file viene salvato non può più andare perso dopo un arresto anomalo: la copia di ripristino viene rimossa solo quando il documento è davvero salvato, e un vecchio processo di copia non può né eliminare una copia più recente né riportare indietro una copia rimossa.
- Il salvataggio arriva sempre a una conclusione: quando il disco è occupato o non disponibile, Dango riprova per un tempo limitato senza bloccarsi, poi ti dice perché e tiene le modifiche non salvate nell’editor invece di restare sospeso o segnalare un successo.
- L’apertura e il salvataggio dei file hanno la precedenza sulle anteprime e sulla manutenzione in background, così un’anteprima Markdown lenta o una cartella molto occupata non trattengono più ⌘S; impostazioni e disposizione delle finestre non vengono più scritte sul thread principale quando il disco è occupato.
- Vai alla definizione, Trova utilizzi e l’elenco dei simboli preparano i risultati fuori dal thread principale, leggono ogni riga direttamente invece di rileggere il file e ignorano le risposte che arrivano dopo che hai digitato o cambiato pannello.
- Quando accetti una proposta della previsione viene sostituita solo la parte modificata del documento, e il controllo dei segreti prima di inviare testo a un provider esterno si applica ora esattamente al testo inviato, anche quando un file viene riaperto con un contenuto diverso.

## Agenti
- Allegare file a un messaggio non li legge più sul thread principale; i file grandi e gli estratti di righe vengono letti solo quanto serve, e gli allegati mantengono il loro ordine indipendentemente da quanto impiega ciascuno.
- Le chiavi API vengono lette dal Portachiavi al momento dell’uso invece di restare in memoria per tutta la sessione, poi vengono cancellate dalla memoria e escluse dall’output diagnostico.
- Dango tiene traccia della memoria occupata da terminali, editor, cronologie degli agenti e immagini e, quando la memoria scarseggia, libera i dati dei pannelli rimasti nascosti per un po’, senza toccare cronologia, scrollback, selezioni o testo non salvato.

## Sicurezza
- La fiducia in un progetto ora segue la cartella a cui punta un link: un link spostato in un’altra cartella viene controllato di nuovo, e un file di fiducia illeggibile blocca le modifiche invece di essere sovrascritto.

## Dango Server
- Le richieste agli agenti ricevono sempre una risposta: un avvio fallito, un arresto anomalo durante una richiesta o una connessione persa chiudono le richieste in attesa con un motivo chiaro, un nuovo processo subentra e nessun comando viene eseguito due volte; la coda ha una dimensione limitata e lascia sempre spazio per fermare una sessione.

## iPhone
- Un thread risulta al lavoro finché i suoi agenti in background sono in esecuzione, anche dopo che la sua risposta è terminata.
- Le esecuzioni e i job CI saltati, annullati o terminati senza risultato vengono mostrati come tali in grigio invece che come riusciti, e un job saltato dice di non avere un log invece di sostenere che il repository non esiste.
- Le bozze della Software Factory si possono mostrare, modificare, avviare ed eliminare sull’iPhone; un pannello di bozza aperto recepisce le modifiche fatte sull’iPhone, e l’iPhone si collega a un server riavviato invece che a quello obsoleto.
