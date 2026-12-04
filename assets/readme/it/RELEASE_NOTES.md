## Software Factory
- «Nuovo ordine di lavoro…» apre un pannello di bozza invece di un piccolo foglio. Descrivi l’obiettivo nello stesso campo di scrittura del pannello AI, con Markdown, e puoi trascinarvi o incollarvi file, immagini e testo; l’app ne conserva delle copie con l’ordine di lavoro e, prima di iniziare, controlla che gli allegati di testo non contengano segreti.
- Scegli tu la procedura: «Con pianificazione» fa scrivere prima la specifica a un pianificatore, «Diretto» inizia subito a costruire.
- Con la pianificazione, il pianificatore può farti domande, a cui rispondi nel pannello, oppure suddividere un obiettivo grande in due-otto sotto-ordini. Puoi unirli, scartarli o commentarli prima che vengano creati; un sotto-ordine che dipende da un altro attende che quello sia stato acquisito e poi parte dal nuovo stato.
- Il pannello dell’ordine di lavoro mostra cosa sta succedendo ora: il turno, il tempo, il costo e le ultime chiamate agli strumenti. Le domande del builder mostrano il loro testo con un campo di risposta, le richieste di permesso mostrano il comando con «Consenti» e «Rifiuta».
- Rivedi il diff direttamente nel pannello: accetta o scarta ogni blocco, segna i file come visti e vedi i rilievi del revisore accanto al loro blocco.
- Il rapporto di verifica è su due livelli: prima i criteri, le verifiche superate e il costo, tutto il resto sotto «Dettagli».
- Un progetto senza comandi di verifica confermati inizia con una configurazione che li rileva, ti fa scegliere cosa copiare anche ed esegue una prova in un worktree tutto suo; solo un’esecuzione di prova verde conferma la configurazione.
- Nomi più chiari: «Rapporto di verifica», «Verifiche», «Percorsi consentiti» e «Assistente». La panoramica vuota spiega i quattro passi di un ordine di lavoro.

## Pannello AI
- Nei pannelli Claude, un subagente o un comando di shell che dura più di 10 secondi passa in background, così la conversazione prosegue mentre lavora.
- Il link al lavoro in background compare solo nei pannelli Claude, gli unici in cui ha effetto.
- Un comando Codex rifiutato dalla sandbox ora compare come scheda di comando a sé, anche quando Codex lo ha eseguito da uno script.
- Con un abbonamento Claude, una conversazione svuotata non mostra più i costi in dollari.

## Spazi di lavoro
- Il pannello di benvenuto di uno spazio di lavoro è la pagina iniziale del progetto: nome, percorso, branch, file modificati e stato della CI, «Inizia» con nuovo thread AI, terminale, Apertura rapida e ordine di lavoro, e «Riprendi» con le ultime sessioni degli agenti della cartella.
- All’avvio la finestra compare dopo mezzo secondo, anche con molti spazi di lavoro: quelli fuori schermo tornano subito dopo.
- La selezione nell’elenco degli spazi di lavoro resta grigia quando l’elenco ha il focus della tastiera.

## Editor
- I suggerimenti inline di rust-analyzer compaiono non appena ha caricato il progetto, senza dover prima scorrere o digitare.
