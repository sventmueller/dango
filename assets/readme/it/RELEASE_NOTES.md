## Spazi di lavoro sui server
- Ogni spazio di lavoro ora vive su un solo server, quello del tuo Mac o un host Linux, e ogni client mostra l’elenco di quel server: collega l’app per Mac o l’app per iPhone a un server e i suoi spazi di lavoro sono lì, senza aggiungerli di nuovo.
- Sia l’app per Mac sia l’app per iPhone creano e rimuovono spazi di lavoro su un server. Rimuoverne uno non elimina mai la sua cartella; se al suo interno sono ancora in esecuzione terminali o agenti, Dango li nomina e chiede conferma prima di fermarli.
- Aggiungere un server e creare uno spazio di lavoro ora sono passaggi separati, così un server può partire vuoto. Su iPhone, un nuovo spazio di lavoro sceglie una cartella nella cartella Inizio del server, può crearne una nuova e chiede Face ID o il codice prima di considerarla attendibile.
- Su Linux, `ide-server workspace list|add|remove|rename|trust` fa lo stesso dalla riga di comando.
- Gli spazi di lavoro esistenti, le cartelle attendibili e le disposizioni delle finestre vengono mantenuti al primo avvio.
- Nella barra laterale, uno spazio di lavoro remoto mostra il suo indirizzo come `ssh://account:folder` al posto dell’interruttore di connessione, in arancione quando è disconnesso e in rosso quando la connessione non è riuscita; Riconnetti, Disconnetti e Modifica connessione si trovano nel suo menu contestuale.

## iPhone
- PDF, immagini, documenti Office e altri file di cui l’iPhone mostra l’anteprima si aprono di nuovo per gli spazi di lavoro su un server che l’iPhone raggiunge direttamente; prima arrivavano solo tramite iCloud, che un server Linux non usa.

## Agenti
- Dopo ogni turno dell’agente integrato di Dango, il pannello AI mostra “N file modificati · Revisiona”: mantieni o scarta ogni modifica, annulla uno scarto e modifica una parte sul posto con un doppio clic.
- L’agente di Dango non può più scrivere in `.git` né leggere le credenziali memorizzate, nemmeno con tutte le autorizzazioni concesse, e rifiuta i comandi che eliminerebbero la tua cartella Inizio, il progetto o il disco.
- Un comando shell dell’agente di Dango può chiedere l’accesso alla rete o cartelle scrivibili aggiuntive per quel solo comando; lo consenti una volta, per il thread o per niente.
- L’agente di Dango modifica in modo più affidabile: più sostituzioni in un solo passaggio, corrispondenza tollerante dell’indentazione e un errore chiaro quando il file è cambiato da quando lo ha letto. Inoltre trova definizioni e riferimenti, rinomina i simboli e applica le azioni sul codice tramite i server di linguaggio.
- Verificato con Claude Code 2.1.348 e Codex 0.178.0.

## Editor
- Il margine mostra le modifiche in stage e non in stage in due tonalità, e il suo popover mette in stage, toglie dallo stage o ripristina una modifica.
- Un nuovo riquadro Problemi raccoglie la diagnostica dei server di linguaggio e gli errori trovati nell’output del terminale, per file, filtrabili per gravità e origine.
- Le occorrenze del simbolo sotto il cursore vengono evidenziate, letture e scritture in due tonalità, e sopra le definizioni compaiono i code lens.
- Rinominare un file nell’albero dei file aggiorna gli import che vi fanno riferimento, dove il server di linguaggio lo supporta.
- Copia un link alla riga corrente o a un commit per GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps e sourcehut.
- La modalità Vim riconosce funzioni, classi, commenti e indentazione come oggetti di testo.
- Task personalizzati con variabili da `tasks.json` nel progetto o per tutti i progetti, con Esegui task ed Esegui di nuovo l’ultimo task; `.vscode/tasks.json` si può importare.
- Il debugger modifica le variabili mentre è in pausa e completa l’input nella sua console, dove l’adattatore lo supporta.

## Git
- Push, pull e fetch chiedono una password o una passphrase in un foglio quando Git ne ha bisogno, e possono conservare una password HTTPS nel Portachiavi.
- Quando sono cambiati meno di 500 file, Git legge lo stato solo di quei file, il che mantiene reattivi i repository grandi.

## Progetti
- Nelle cartelle attendibili, Dango carica l’ambiente di `direnv` (`.envrc`) e `mise` (`mise.toml`) per terminali, task e server di linguaggio.
- Quando non è installata una versione adatta di Node, Dango propone di scaricare una versione LTS verificata per i server di linguaggio JavaScript e TypeScript e per il debugger.

## Affidabilità
- Dango si accorge quando si blocca o si è chiuso inaspettatamente, lo registra nel suo log e propone un rapporto all’avvio successivo; tutto resta sul tuo Mac.
- L’uscita non resta più in attesa dietro un messaggio di errore su uno spazio di lavoro che compare mentre Dango esce.
- Annullare subito dopo una rinomina su più file ripristina anche i file che non sono aperti.
- Il terminale non smette più di disegnare quando più finestre chiedono il loro font nello stesso momento.
- I comandi rinominati nelle tue abbreviazioni da tastiera vengono aggiornati automaticamente.
- Dopo l’apertura di un file con un doppio clic nell’albero dei file, il clic successivo non va più perso: i pannelli di PDF, documenti Word e archivi si chiudono di nuovo al primo clic sul pulsante di chiusura.
