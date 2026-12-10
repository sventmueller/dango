## Impostazioni
- La finestra delle impostazioni è organizzata come quella di macOS: le pagine in una barra laterale con i loro simboli, il nome della pagina come titolo della finestra e ogni pagina in sezioni di riquadri arrotondati, con il titolo di una riga a sinistra, il suo interruttore o controllo a destra e la sua spiegazione in grigio sotto. La pagina “Generali” è suddivisa in finestre, dimensioni font, editor, browser e sincronizzazione.

## Spazi di lavoro e Git
- Git ha un simbolo tutto suo nella barra attività, due branch che si uniscono, con il numero di modifiche nell’angolo.
- L’elenco degli spazi di lavoro è più calmo: ogni riga mostra il nome sopra la cartella che hai scelto e ciò che ti aspetta, senza simbolo della cartella.

## Agenti
- I permessi di Codex restano a te: salvo indicazioni diverse, Codex 0.175 affida i permessi di alcune sessioni OpenAI a un proprio agente revisore, perciò Dango ora chiede sempre che arrivino a te.
- Con Claude Code 2.1.341 un thread di Claude prosegue di nuovo con un altro account; altrimenti questa versione rifiuta di riprendere una sessione avviata da un altro account.
- Il menu degli account mostra di nuovo la sua prima intestazione, e gli account fanno a meno della scintilla dell’agente; sono le intestazioni a raggrupparli.

## Corretto
- Cambiare spazio di lavoro poteva lasciare la finestra senza più disegnarsi e rifiutare ogni avviso, compresa la conferma di uscita, quando AppKit sollevava un errore mentre raggruppava di nuovo i pannelli. Ora il cambio si conclude sempre e la finestra ritrova i suoi pannelli.
- Tutte le dipendenze sono aggiornate alla loro versione più recente.
