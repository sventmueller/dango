## Editor
- La tavolozza dei comandi (⇧⌘P) elenca ogni comando della barra dei menu con la sua scorciatoia e il percorso del menu, e lo esegue come fa il menu.
- «Espandi selezione» (⌃⇧⌘→) e «Riduci selezione» (⌃⇧⌘←) allargano la selezione passo dopo passo al codice che la circonda e la riducono di nuovo. La compressione, la struttura, i percorsi di navigazione e lo scorrimento fisso ora funzionano anche senza server di linguaggio per Rust, Go, TypeScript, JavaScript, Python e JSON.
- Con più cursori, un accento digitato con un tasto morto o scelto dal menu di un tasto tenuto premuto viene inserito a ogni cursore, e un cursore aggiunto sopra o sotto arriva dove andrebbe il tasto freccia, anche accanto alle emoji e sulle righe a capo.
- I file da 20 MB in su, e quelli con una riga più lunga di 10.000 caratteri come i bundle minificati, si aprono in sola lettura senza colori, compressione e server di linguaggio, con un avviso sopra il testo.
- Scrivere in file molto grandi è più veloce: in un file di 10 MB ogni tasto appare entro circa 11 ms.
- TypeScript e JavaScript mostrano suggerimenti inline per i nomi e i tipi dei parametri.
- I build tag di Go impostati come `goBuildTags` nel file `.dango/settings.json` del progetto arrivano a gopls, così i file con vincoli di build ricevono i loro errori e completamenti.

## Modifiche dall’esterno
- Un checkout Git o un agente che modifica molti file in una volta non blocca più l’app.
- I file aperti in cartelle che l’elenco dei file non ha mai espanso seguono subito una modifica sul disco, non solo quando Dango passa in primo piano.
- Un editor senza modifiche non salvate mantiene il cursore, la riga in cima allo schermo e la cronologia di annullamento quando un agente riscrive il suo file.
- Una rinomina su più file si annulla in tutti con un solo ⌘Z, anche nei file che nessun editor mostra, purché nessuno di essi sia cambiato nel frattempo.

## Barra degli strumenti
- Il pulsante del branch ha una larghezza fissa, così cambiare branch non fa più scattare la barra degli strumenti; i nomi di branch lunghi vengono abbreviati.
