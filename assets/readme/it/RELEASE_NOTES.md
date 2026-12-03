## Spazi di lavoro remoti
- «Computer remoto…» sotto «+» nel riquadro Spazi di lavoro apre uno spazio di lavoro su un’altra macchina tramite SSH, accanto alle tue cartelle. Terminali e agenti AI girano lì; la sua riga mostra l’account, la cartella e la connessione, e il menu contestuale offre «Riconnetti», «Scollega» e «Modifica connessione…». Dopo un riavvio si ricollega.
- L’elenco dei file, la ricerca, «Apertura rapida» e l’anteprima lavorano su una copia di sola lettura dei file che segue il server. Salvataggio, creazione, rinomina ed eliminazione avvengono sul server.
- Git gira sul server: stato, stage, commit, scarto delle modifiche, stash e push, con i segni delle modifiche nell’editor.
- I server di linguaggio girano su questo Mac sulla copia, senza avviare nulla di ciò che il progetto configura. Test, Prettier, Docker, porte inoltrate, CI e punti di ripristino girano sul server non appena hai scelto «Esegui sul server».
- Il debugger avvia il suo adattatore sul server per Go, Node.js, Python e Rust (lì Rust richiede LLDB); i punti di interruzione si impostano e scattano nei file della copia.

## Spazi di lavoro
- Il punto di uno spazio di lavoro nel riquadro Spazi di lavoro segue subito i suoi agenti.
