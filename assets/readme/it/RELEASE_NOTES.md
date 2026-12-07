## Editor
- Shift-Tab riduce di un livello il rientro delle righe che tocca, mantiene una selezione di righe intere ed è un unico passo di annullamento, come Tab; le righe vuote di una selezione restano come sono, così Shift-Tab annulla Tab.
- Enter aumenta il rientro dopo le parole che aprono un blocco, e quelle che lo chiudono tornano alla profondità del suo inizio; in Python la riga dopo `return`, `pass`, `raise`, `break` o `continue` torna indietro di un livello.
- CSS, SCSS e Less sono colorati per intero: selettori, proprietà, valori, unità e at-rule come `@font-face`. Lua prende i suoi colori dal server di linguaggio dove nessun lexer lo colora.
- La formattazione con un server di linguaggio o con il Prettier del progetto lascia il cursore e la selezione sui caratteri che non cambia e mantiene l’a capo alla fine del file; “Formatta documento” e “Rinomina” sono proposti solo dove un server o Prettier sanno farlo.
- Un file si apre con il cursore all’inizio; un file Latin-1 dice perché si apre in sola lettura; la barra di un file modificato o eliminato fuori da Dango tiene i suoi pulsanti sul bordo destro.
- La digitazione con più cursori si annulla come quella con un cursore solo, un doppio spazio nel codice non diventa più un punto, e ⌥⇧F formatta il documento invece di scrivere “Ï”.
- Il blame a fine riga compare appena il cursore ci arriva, non solo dopo una modifica della riga, e in modalità con restrizioni i colori della sintassi compaiono subito.
- L’anteprima Markdown mostra l’intero documento dopo “Vai alla definizione”, non solo il suo titolo.

## Server di linguaggio
- Le informazioni sul simbolo mostrano codice, titoli, enfasi e caratteri HTML come tali, senza backtick, asterischi o `&lt;`; un clic sulla parola sotto le informazioni aperte posiziona il cursore, e le informazioni scompaiono quando un annullamento ne cambia il testo.
- Il messaggio di errore compare quando il puntatore si ferma sul problema, non solo quando ci salti.
- L’aiuto sulle firme si apre quando un completamento lascia il cursore dentro una chiamata, segue il cursore quando un suggerimento inline prima di esso cambia larghezza, mostra la sua documentazione formattata, tiene il passo quando scrivi più in fretta di quanto risponda il server, e funziona in Java.
- Gli elenchi di completamento si chiudono quando il cursore si sposta altrove, e un file con due server, come CSS con Emmet, elenca le voci del secondo server quando il primo non ne ha. I completamenti di Lua inseriscono parentesi e segnaposto, e Lua mostra i suggerimenti inline.
- Le correzioni rapide tralasciano i refactoring che il server disattiva; le correzioni del server CSS vengono applicate; la ridenominazione con gopls e clangd raggiunge i file che nessun editor ha aperto, anche la seconda volta.
- “Apertura rapida” trova i simboli con `#` mentre il server di un editor è in esecuzione, va a `file:line`, trova i file che Git traccia anche se una regola di esclusione li copre, e apre il simbolo scelto con il nome selezionato; “Indietro” dopo “Vai alla definizione” verso un file appena aperto fa un solo passo.
- La barra di stato propone di installare il server principale mancante di HTML e CSS invece di un secondo server.

## Esecuzione, test e debug
- L’output dei test di go test e nextest si legge come testo, e “Output dell’esecuzione dei test” si apre dall’inizio; un test fermato dall’utente non conta più come fallito.
- “Trova test” con nextest elenca i test; una cartella senza strumento di test, o con uno strumento che non sa elencarli (Python senza pytest), dice perché invece di mostrare un riquadro vuoto; dopo il solo elenco il riquadro dice “Nessun test ancora eseguito”.
- “Esegui il debug del test” compila il programma di test Rust del pacchetto a cui appartiene il test e ferma una sola volta un test Python che fallisce, non di nuovo all’uscita di pytest.
- Il debugger si ferma a un panic di Rust con le toolchain attuali, mostra l’output dei programmi Go, tiene i messaggi dell’adattatore separati dall’output del programma, e resta reattivo con 200.000 righe di output.
- Due variabili con lo stesso nome compaiono ciascuna nella propria riga; un adattatore di debug mancante indica il linguaggio; un `launch.json` modificato compare subito nel menu, e la configurazione scelta si vede nel suo menu.
- L’icona del test nel margine non è più tagliata, e un clic su di essa esegue il test invece di impostare un punto di interruzione.

## Agenti
- Il riquadro degli agenti dice “Ancora nessuna sessione” e offre un modo per avviarne una finché una cartella non ne ha.
- Dopo un riavvolgimento, un singolo file viene indicato come “1 file ripristinato”, una conversazione compare una sola volta sotto “Riprendi”, un errore di OpenCode compare una sola volta, e un pannello Codex o OpenCode riavvolto torna dopo un riavvio con il proprio agente.
- Una sessione di Claude ripresa conserva l’ora di ogni voce; una sessione di Claude rinominata e un pannello AI archiviato ma aperto tornano dopo i riavvii; un avvio di Claude non riuscito mostra il suo errore una sola volta.
- Il campo di input AI prende la selezione corrente dell’editor dopo un cambio di pannello, e un errore di OpenCode non propone più di accedere a Claude.
- In un pannello Claude, /mcp apre l’overlay MCP e un semplice /config apre le impostazioni; i nomi lunghi negli overlay degli agenti vanno a capo invece di essere troncati.

## Software Factory
- La barra delle stazioni di un ordine di lavoro è larga quanto le sue stazioni, conta “Accettazione” come raggiunta una volta accettato l’ordine, e il suo “9 min fa” continua ad avanzare anche quando nessun ordine di lavoro è in esecuzione.
- Il modulo “Nuovo ordine di lavoro” sta nella finestra senza allargarla, mostra in grigio ciò che manca ancora finché non inserisci qualcosa, e il suo campo vuoto “Comando di verifica” conserva ciò che digiti.
- I pulsanti della lista di priorità sono attivi solo dove fanno qualcosa, e il pulsante di conferma della configurazione appare come principale solo quando fa qualcosa.

## File, pannelli e finestre
- Il riquadro File dice “Impossibile trovare la cartella” quando la cartella aperta viene rinominata o eliminata e la elenca di nuovo appena torna; una cartella senza permesso di lettura lo dice; un doppio clic tiene un file nel proprio pannello.
- I clic sulla barra dei pannelli raggiungono il pannello sotto il puntatore dopo un riavvio con spazi di lavoro ripristinati o dopo l’apertura di un file in uno spazio di lavoro in background, e i pannelli conservano le loro icone; un pannello in background mostra le modifiche non salvate.
- Un nuovo pannello aperto con “+” si apre dove si trova ora la finestra; “Unisci tutte le finestre” unisce ogni finestra con il suo contenuto; ⌘W chiude le impostazioni e la finestra del registro ACP.
- Gli spazi di lavoro ripristinati all’avvio conservano l’ordine dei loro pannelli e riportano i pannelli di immagini, PDF e disegni; la domanda di fiducia di uno spazio di lavoro in background aspetta finché non passa in primo piano.
- Sostituisci nel progetto raggiunge i file il cui pannello ripristinato non era ancora stato mostrato, e la tavolozza dei comandi si apre davanti alla barra laterale e all’Inspector nel pannello corrente.

## Terminale e Git
- “⋯ righe nascoste: 3” di un blocco compresso si espande con un clic, e la barra di un blocco di comando non copre più il comando.
- Dopo un cambio di branch rifiutato, il riquadro Git mostra il branch corrente; annullare un messaggio di commit scritto dall’AI rimuove anche la sua nota.

## Impostazioni
- Prezzi e budget compaiono con la virgola decimale dove il formato della tua zona la usa; la finestra delle impostazioni aperta mostra subito le modifiche fatte su un altro Mac, nei menu o nella barra laterale.
- “Regole salvate di Claude” mostra per intero la colonna “Vale per”.

## App
- Riaprire Dango subito dopo essere usciti lo avvia, invece di mostrare una finestra che sparisce subito; l’uscita non segnala più la fine della connessione di uno spazio di lavoro remoto, e la finestra di dialogo delle modifiche non salvate nomina un singolo file e dice “Salva”.
- Dopo che hai dato fiducia a una cartella, la barra di stato non dice più che le proposte funzionano solo nelle cartelle attendibili.
- La finestra di dialogo della connessione remota dice che Git, test, container e debugger vengono eseguiti sul server una volta che lo permetti, e il riquadro Container tiene aggiornata l’età di un container.
- I testi inglesi scrivono “…” senza spazio prima, come fa macOS, e nelle lingue da destra a sinistra le frecce dell’albero dei file e della ricerca puntano nella direzione giusta.
- JSON viene letto con serde_json 1.0.157, che corregge due vulnerabilità pubblicate nella lettura di input non attendibili.
