<p><img src="../../readme-icon.png" alt="Icona di Dango" width="147" height="147"></p>

# Dango

**L’editor nativo per macOS per lavorare con gli agenti di programmazione.**

Dango riunisce il codice, gli agenti che lo modificano e tutto ciò che li circonda in un’unica finestra, con ogni progetto come spazio di lavoro nella sua barra laterale, su questo Mac o su un server tramite SSH: un editor con server di linguaggio e previsioni durante la digitazione, terminali, un browser, Git, CI, un debugger e thread AI con Claude, Codex, Antigravity, OpenCode o un agente integrato nell’app. La Software Factory trasforma un obiettivo in un ordine di lavoro che gli agenti pianificano, costruiscono e verificano mentre tu approvi il piano e accetti il risultato, e l’app per iPhone tiene d’occhio i tuoi agenti quando sei lontano dal Mac. Ogni agente lavora nella stessa cronologia, chiede prima di modificare file o eseguire comandi e lascia un punto di ripristino prima di ogni prompt, così puoi rivedere e riavvolgere ciò che ha fatto, messaggio per messaggio. Nulla di ciò che una cartella configura viene eseguito prima che tu ti fidi di essa, e il testo esterno arriva a un agente contrassegnato come non attendibile. Detta nell’editor e nel campo del messaggio; il riconoscimento vocale può restare sul tuo Mac. Dango è scritto in Rust su veri controlli AppKit, senza Electron, parla 35 lingue e non ha telemetria.

[![Scarica Dango (Apple Silicon)](https://img.shields.io/badge/Scarica_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Scarica Dango (Intel)](https://img.shields.io/badge/Scarica_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): firmati e autenticati da Apple, per macOS 14 o versioni successive su Apple Silicon e Intel.

**Hai trovato un bug?** [Apri una issue](https://github.com/sventmueller/dango/issues/new) e indica con quale agente e in che tipo di progetto si è verificato.

[![Rust, edizione 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 o successivo](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon e Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit tramite objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminale: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 lingue dell’interfaccia](https://img.shields.io/badge/languages-35-4C9A2A) ![Nessuna telemetria](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Firmato con Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licenza: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licenza)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · **Italiano** · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Indice

- [Funzioni in breve](#funzioni-in-breve)
- [Requisiti](#requisiti)
- [Installazione](#installazione)
- [Primi passi](#primi-passi)
- [Spazi di lavoro](#spazi-di-lavoro)
  - [Spazi di lavoro remoti](#spazi-di-lavoro-remoti)
- [Agenti AI](#agenti-ai)
  - [La cronologia](#la-cronologia)
  - [Permessi e modalità](#permessi-e-modalità)
  - [Punti di ripristino e worktree](#punti-di-ripristino-e-worktree)
  - [Strumenti per gli agenti](#strumenti-per-gli-agenti)
  - [Passare un thread](#passare-un-thread)
  - [Account](#account)
- [Software Factory](#software-factory)
- [Automazione](#automazione)
- [App per iPhone](#app-per-iphone)
  - [Installare l’app sul tuo iPhone](#installare-lapp-sul-tuo-iphone)
- [Editor](#editor)
- [Server di linguaggio](#server-di-linguaggio)
- [Test](#test)
- [Debugger](#debugger)
- [Terminale](#terminale)
- [Browser](#browser)
- [Git](#git)
- [CI](#ci)
- [Container](#container)
- [Markdown](#markdown)
- [Dettatura](#dettatura)
- [Fiducia](#fiducia)
- [Sandbox](#sandbox)
- [Aspetto e accessibilità](#aspetto-e-accessibilità)
- [Lingue](#lingue)
- [Abbreviazioni da tastiera](#abbreviazioni-da-tastiera)
- [Privacy e sicurezza](#privacy-e-sicurezza)
- [Dove si trovano i dati](#dove-si-trovano-i-dati)
- [Limiti noti](#limiti-noti)
- [Compilare dal codice sorgente](#compilare-dal-codice-sorgente)
- [Licenza](#licenza)

## Funzioni in breve

- **Tutti gli agenti in una cronologia.** Claude tramite il suo comando `claude`, Codex, Antigravity e OpenCode tramite l’Agent Client Protocol, altri dal registro ACP e un agente integrato nell’app per Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama e LM Studio. Risposte, chiamate agli strumenti, richieste di permesso, piani, cose da fare, subagenti e task in background hanno lo stesso aspetto, qualunque agente sia in esecuzione.
- **Rivedere e riavvolgere.** Prima di ogni prompt, Dango conserva un punto di ripristino. Ciò che un agente ha modificato si può rivedere e riavvolgere per messaggio, e un thread può lavorare in un proprio worktree Git e consegnare il lavoro con un’unione o un cherry-pick.
- **Agenti che usano Dango.** Ogni agente riceve gli strumenti di Dango senza alcuna configurazione: avvia altri agenti e li segue, interroga i server di linguaggio, guarda la tua pagina in un proprio pannello del browser e legge terminali e log della CI. Tutto ciò che ha un effetto ti viene chiesto prima. Un thread arrivato al limite prosegue con un altro agente.
- **Spazi di lavoro, locali e remoti.** Ogni progetto è uno spazio di lavoro nella barra laterale della finestra; un clic passa da uno all’altro, e gli altri continuano a funzionare. Uno spazio di lavoro può anche trovarsi su un server: Dango si collega con il tuo `ssh`, vi esegue terminali, Git e agenti e conserva una copia di sola lettura sul Mac. File, terminali, pagine web, thread AI, diff e anteprime sono pannelli di macOS, e un pannello si divide in aree. La barra laterale contiene Spazi di lavoro, File, Ricerca, Agenti, Software Factory, Automazione, Git, Test, Debug, Container e CI.
- **La Software Factory.** Un ordine di lavoro è un obiettivo con criteri verificabili. Agenti con ruoli fissi lo pianificano, lo costruiscono e lo revisionano in un proprio worktree; tu approvi il piano e accetti il risultato, e nulla viene unito senza di te.
- **L’automazione.** Il prompt di un agente, uno script o un ordine di lavoro agli orari che imposti, su questo Mac o su un server, anche con Dango chiuso. Le issue di GitHub e GitLab vengono realizzate solo dopo il via libera di un maintainer.
- **L’app per iPhone.** I tuoi spazi di lavoro, thread degli agenti, ordini di lavoro, Git, CI, terminali e file sul telefono, tramite il tuo iCloud: rispondi alla domanda di un agente, invia un prompt, guarda cosa ha modificato o parla con l’app in auto. Non è ancora nell’App Store; vedi [Installare l’app sul tuo iPhone](#installare-lapp-sul-tuo-iphone).
- **Un vero editor di codice.** Colori della sintassi, più punti di inserimento, compressione del codice, `.editorconfig`, server di linguaggio per 21 linguaggi con completamento, vai alla definizione, riferimenti, rinomina, correzioni rapide e gerarchie, e previsioni durante la digitazione da GitHub Copilot o da un modello locale.
- **Debugger, Git e CI integrati.** Punti di interruzione ed esecuzione passo passo per Rust, C, C++, Swift, Go, JavaScript, TypeScript e Python; mettere in stage singoli blocchi, branch, stash, conflitti e un grafo dei commit; esecuzioni, job e log da GitHub Actions e GitLab CI.
- **Il terminale di Tapa.** Blocchi di comandi di cui copi, salvi o passi a un agente l’output, un campo di input con proposte dalla tua cronologia e dal progetto, la ricerca in tutta la cronologia, immagini da Kitty, Sixel e iTerm2, e notifiche e avanzamento dei programmi che vi girano.
- **Prudente con le tue cartelle.** Una cartella di cui non ti fidi non avvia nulla: né processi Git, né server di linguaggio, né hook, né agenti. I comandi Git distruttivi non vengono mai consentiti per sempre, e i commit vengono controllati alla ricerca di segreti.
- **Dettatura.** Parla nell’editor e nel campo del messaggio, online tramite OpenAI o Groq oppure in locale con Whisper e Parakeet.
- **Nativo fino in fondo.** Finestre, pannelli, menu e barre degli strumenti AppKit, TextKit 2 per l’editor, Metal per il terminale, WebKit solo nel pannello del browser. Modalità scura, Aumenta contrasto e VoiceOver funzionano come in ogni app per Mac.
- **Nella tua lingua.** L’interfaccia è disponibile in 35 lingue: arabo, catalano, cinese (semplificato), cinese (tradizionale), croato, ceco, danese, olandese, inglese, finlandese, francese, tedesco, greco, ebraico, hindi, ungherese, indonesiano, italiano, giapponese, coreano, malese, norvegese, polacco, portoghese (Brasile), portoghese (Portogallo), rumeno, russo, slovacco, sloveno, spagnolo, svedese, tailandese, turco, ucraino e vietnamita.

## Requisiti

- macOS 14 Sonoma o versioni successive, su Apple Silicon o Intel. Dango viene sviluppato e testato su macOS 27.
- Per i thread AI, l’agente che vuoi usare; vedi [Agenti AI](#agenti-ai).
- Per i server di linguaggio e gli adattatori di debug, che Dango installa quando lo chiedi: Go per gopls e `dlv`; Node.js per i server di TypeScript, Python, PHP, JSON, YAML, CSS, HTML e shell e per il debugger JavaScript; i Xcode Command Line Tools per clangd, sourcekit-lsp e `lldb-dap`. rust-analyzer viene scaricato dalle sue release su GitHub.
- Per le previsioni durante la digitazione, un piano GitHub Copilot (basta quello gratuito) o un modello fill-in-the-middle in Ollama o LM Studio.
- Per gli spazi di lavoro remoti, accesso `ssh` a un server Linux o macOS con `sha256sum` o `shasum`, `find` e `mv`; lì non serve installare nulla.
- Per l’app per iPhone, un iPhone con iOS 18 o versioni successive, con accesso allo stesso Account Apple del Mac, e per il controllo vocale una tua chiave OpenAI.

## Installazione

**Dall’immagine disco.** Ogni versione ha due immagini disco, `Dango-<version>-arm64.dmg` per Apple Silicon e `Dango-<version>-x86_64.dmg` per Intel, entrambe firmate con un Developer ID e autenticate da Apple. Apri quella per il tuo Mac e trascina Dango nella cartella Applicazioni. Homebrew sceglie quella giusta con `brew install --cask sventmueller/tap/dango`.

**Aggiornamenti.** Dango installato dall’immagine disco si mantiene aggiornato con [Sparkle](https://sparkle-project.org). Al secondo avvio chiede se può cercare aggiornamenti da solo; finché non acconsenti, non effettua alcuna richiesta. **Dango › Verifica aggiornamenti…** controlla subito. Gli aggiornamenti sono firmati con la chiave propria dell’app, che Sparkle verifica prima di installare qualsiasi cosa. Una versione compilata da te non ha l’aggiornamento automatico.

**Dal codice sorgente.** Vedi [Compilare dal codice sorgente](#compilare-dal-codice-sorgente), poi sposta `target/release/Dango.app` in `/Applications`.

**Il comando da terminale.** **Dango › Installa il comando “dango”…** scrive un piccolo script in `~/.local/bin/dango`, senza diritti di amministratore; `~/.local/bin` deve essere nel tuo `PATH`. Poi `dango .` apre la cartella corrente e `dango file.rs` un file. Dango non sostituisce mai lì un file che non ha scritto lui stesso.

## Primi passi

1. **Apri una cartella** con ⌘O o `dango <folder>`. La prima volta Dango chiede se ti fidi di essa (vedi [Fiducia](#fiducia)).
2. **La barra laterale** passa tra Spazi di lavoro, File (⌘1), Ricerca (⌘2), Agenti (⌘3), Software Factory (⌘9), Git (⌘4), Test (⌘5), Debug (⌘6), Container (⌘8) e CI (⌘7); un clic destro nasconde quelli che non usi, e ⌃⌘S chiude la barra laterale.
3. **Ogni documento è un pannello** della finestra, i pannelli propri di macOS. Il “+” alla fine della barra dei pannelli e ⌘T offrono un nuovo file, un terminale, il browser e ogni agente installato, anche in un proprio worktree Git; tenendo premuto il “+” compare lo stesso come menu. **Vista › Aree** divide un pannello a destra (⌃⌘T) o in basso (⌃⌥⌘T).
4. **Apertura rapida** con ⌘P trova i file, e con `#` i simboli del progetto; ⇧⌘F cerca e sostituisce nel progetto.
5. **Parla con un agente** in un pannello AI. ⌘Esc porta il focus della tastiera nel suo campo del messaggio e indietro.
6. **Impostazioni** con ⌘, contiene le pagine Generali, Terminale, CI, Agenti, Software Factory, Agente integrato, Server di linguaggio, Dettatura e Previsione.

La barra degli strumenti contiene indietro e avanti tra i punti che hai modificato (⌃- e ⌃⇧-), il branch, i pulsanti per un nuovo terminale, thread AI e pannello del browser, Dividi a destra e Dividi in basso, il campo di input del terminale, Apertura rapida e la panoramica Attività, che elenca tutto ciò che è in esecuzione. Il primo pannello di uno spazio di lavoro è la sua pagina iniziale, con il branch, le modifiche e lo stato CI del progetto e le sessioni recenti da riprendere. **Apri a lato** nel menu contestuale di un file mostra un secondo documento accanto al primo. Dopo un riavvio o un arresto anomalo ogni finestra torna con i suoi pannelli, e gli editor con testo non salvato tornano con quel testo. Immagini, audio, video, font e documenti Office si aprono in un pannello tramite Quick Look, i PDF tramite PDFKit.

## Spazi di lavoro

Il riquadro Spazi di lavoro in cima alla barra laterale elenca i progetti di una finestra. Un clic passa a uno di essi mentre gli altri continuano a funzionare, e un punto indica uno spazio di lavoro i cui agenti lavorano o ti aspettano. Trascina le righe per riordinarle; il menu contestuale rinomina, mostra nel Finder, copia il percorso o rimuove uno spazio di lavoro, e il “+” offre le cartelle recenti e **Computer remoto…**. Una cartella che apri si aggiunge alla finestra in primo piano, **Finestra › Nuovo spazio di lavoro…** ne aggiunge uno, e ⌃⌘] e ⌃⌘[ passano al successivo e al precedente. All’avvio le finestre tornano con i loro spazi di lavoro. **Impostazioni › Generali › Spazi di lavoro nella barra laterale** disattiva questa funzione, e ogni cartella torna ad avere una propria finestra.

### Spazi di lavoro remoti

**Computer remoto…** nel riquadro Spazi di lavoro, oppure **File › Apri cartella su un computer remoto…**, apre una cartella su un server tramite SSH. Dango usa lo `ssh` del sistema con la tua configurazione e le tue chiavi e non installa nulla sul server. La riga mostra l’account, la cartella e se la connessione è attiva; il suo menu contestuale riconnette, scollega o modifica la connessione, e lo spazio di lavoro si riconnette dopo un riavvio.

- **Sul server:** terminali, agenti, salvataggio, creazione, rinomina ed eliminazione di file, e Git con stato, stage, commit, stash e push. Il debugger vi viene eseguito per Go, Node.js, Python e Rust (Rust richiede LLDB sul server).
- **Sul Mac:** una copia di sola lettura della cartella, che leggono l’elenco dei file, la ricerca, Apertura rapida, l’anteprima e i server di linguaggio. Solo il mirror di Dango vi scrive.
- **Dopo che lo chiedi:** test, Prettier, Docker, porte inoltrate, CI, punti di ripristino e agenti si avviano sul server solo dopo **Esegui sul server…**, perché lì eseguono il codice del progetto.

## Agenti AI

| Agente | Come viene eseguito | Di cosa ha bisogno |
|---|---|---|
| Claude | il comando `claude`, con cui Dango parla direttamente tramite il suo protocollo stream-json | `claude` installato e con accesso effettuato; Dango cerca nel `PATH` della shell di login, in `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` e `/usr/local/bin`. L’accesso avviene solo in `claude` stesso |
| Codex | `codex-acp` tramite l’Agent Client Protocol (ACP) | Node.js e npm; Dango installa il pacchetto a versione fissata quando lo chiedi |
| Antigravity | `agy acp` | il tuo `agy` nel `PATH`, oppure il download a versione fissata, installato quando lo chiedi |
| OpenCode | `opencode acp` | il tuo `opencode` nel `PATH`, oppure il download a versione fissata, installato quando lo chiedi |
| Altri agenti ACP | dal registro ACP, scaricato solo quando lo chiedi | ciò che indica la voce del registro; le voci senza checksum si installano solo dopo la tua conferma |
| Agente integrato | integrato nell’app, con strumenti per file, ricerca, comandi, diagnostica e richieste web | una chiave API per Anthropic, OpenAI, Google Gemini o OpenRouter, conservata nel portachiavi; Ollama o LM Studio su questo Mac senza chiave; qualsiasi server che parli l’API di OpenAI o di Anthropic |

**Impostazioni › Agenti** mostra quali agenti ha questo Mac, installa gli altri e i loro aggiornamenti e apre il registro ACP. Gli agenti che Dango installa sono fissati a versioni testate e verificati con i checksum pubblicati (npm integrity o SHA-256); Dango non esegue pacchetti `npx` senza versione.

### La cronologia

Ogni agente lavora in un pannello AI con la stessa cronologia: risposte, chiamate agli strumenti con il loro output, richieste di permesso, domande, piani da approvare e commentare (⌥⌘K), cose da fare, subagenti e task in background. Due pulsanti nell’intestazione del pannello elencano i subagenti e i processi in background in esecuzione. Menziona un file, `@terminal` o `@browser` per passarne il contenuto all’agente. Un punto verde sul pannello indica una sessione al lavoro, uno rosso una sessione che ti aspetta, e una notifica avvisa quando termina o attende mentre guardi altrove. Per Claude, la riga di stato mostra il contesto e l’utilizzo.

### Permessi e modalità

I nuovi thread iniziano nella modalità “Manuale”: l’agente chiede prima di modificare file o eseguire comandi. Per i comandi Git distruttivi (`push --force`, `reset --hard`, `clean -fd`) Dango non offre “Consenti sempre”. L’agente integrato conserva le sue regole “Consenti sempre” per progetto, le elenca in **Impostazioni › Agente integrato** e chiede ogni volta per i comandi Git distruttivi, qualunque cosa sia salvata; Claude e gli agenti ACP conservano tali regole nella propria configurazione. Con “Consenti tutto” e senza sandbox, il thread mostra un avviso permanente.

### Punti di ripristino e worktree

Prima di ogni prompt, Dango conserva un punto di ripristino, come commit sotto `refs/ide-checkpoints/` nel repository del progetto, o in una propria cartella per un progetto senza Git; un normale push o fetch non li porta mai con sé. Ciò che un agente ha modificato si può rivedere e riavvolgere per messaggio. Un thread può lavorare in un proprio worktree Git: il riquadro Git mostra cosa ha modificato e ne riprende il lavoro con un’unione o un cherry-pick.

### Strumenti per gli agenti

Gli agenti dei tuoi thread ricevono gli strumenti propri di Dango all’avvio, tramite un server MCP locale chiamato `dango`; i loro file di configurazione restano come sono. Con questi strumenti un agente

- legge altri thread, anche quelli precedenti e ciò che hanno modificato, terminali, esecuzioni della CI, ordini di lavoro e quanto resta dei tuoi abbonamenti, vede cosa hai aperto e selezionato, ti mostra un file o un diff e ti invia una notifica;
- avvia altri agenti in pannelli propri, al massimo tre alla volta, li segue e li ferma. Un agente avviato così lavora nella modalità più vicina a quella dell’agente che l’ha avviato e non può avviarne altri. **Interrompi tutto** nel riquadro Agenti li ferma tutti insieme;
- trova definizioni, utilizzi, chiamanti, tipi, implementazioni, documentazione e problemi con i server di linguaggio installati da Dango, avviando quello giusto se nessuno è in esecuzione, rinomina in tutto il progetto, formatta e sposta i file insieme ai loro import;
- esegue i tuoi test nel riquadro Test e usa il debugger: punti di interruzione, esecuzione passo passo, variabili ed espressioni, in una sessione che puoi seguire;
- usa un browser proprio con fino a otto pannelli e nessuno dei tuoi accessi: legge pagine, clicca, trascina, digita, compila moduli, risponde alle finestre di dialogo, carica e scarica file, esegue JavaScript, legge la console e le richieste di rete, risponde alle richieste al posto del server e mostra una pagina in un’altra dimensione, in scuro o come il browser di un iPhone. Scatta immagini della pagina, intera o di un solo elemento, e salva PDF. Un agente in uno spazio di lavoro remoto vi apre il `localhost` della propria macchina;
- apre terminali, vi digita e li chiude, fa commit e push, riesegue i job della CI, guida gli ordini di lavoro e imposta automazioni.

Leggere nel progetto dell’agente non chiede nulla. Avviare agenti, eseguire test e programmi, leggere un altro progetto e ogni sito web al di fuori di questo Mac vengono chiesti una volta per progetto, e le pagine incorporate da altri siti restano vuote finché il loro sito non è consentito; terminali, commit, push, CI, ordini di lavoro, automazioni e ogni caricamento su un sito web vengono chiesti ogni volta. I caricamenti accettano solo file del progetto o della cartella propria del browser, e nessuno che sembri contenere chiavi o password. Nessuno strumento risponde alle richieste di permesso, accetta ordini di lavoro, considera attendibile una cartella o modifica le impostazioni di sicurezza. Ciò che hai consentito si può revocare in **Impostazioni › Agenti**, dove si possono anche disattivare gli strumenti, e separatamente il browser, i server di linguaggio e i test con il debugger.

Claude, Codex, OpenCode e Antigravity possono usare gli strumenti anche da qualsiasi altro terminale: Dango chiede una volta se registrarsi presso di loro, tramite il loro comando `mcp add`, e ognuno ha il proprio interruttore nella stessa pagina.

### Passare un thread

**Passa a**, nell’intestazione di un thread, nel menu contestuale del riquadro Agenti e nell’avviso di un limite raggiunto, apre un pannello con un altro agente nella stessa cartella. Questo riceve come primo messaggio il compito, una cronologia abbreviata e i file modificati, e prosegue. L’agente precedente non deve aiutare, quindi funziona anche quando è al limite; il suo thread resta e indica chi l’ha preso in carico. Un agente a cui lo chiedi può passare il suo compito da sé, con un proprio riepilogo.

### Account

**Impostazioni › Agenti › Usa più account** aggiunge un menu degli account alla barra degli strumenti. Passa tra il tuo accesso a `claude` o `codex`, altri abbonamenti, ciascuno con accesso effettuato tramite `claude auth login` o `codex login` in una propria cartella di configurazione, e chiavi API, che restano nel portachiavi. Il menu mostra i limiti di cinque ore e settimanali di ogni abbonamento, e le nuove sessioni e gli ordini di lavoro usano l’account che hai scelto.

## Software Factory

La Software Factory (⌘9) esegue gli ordini di lavoro: un obiettivo con criteri verificabili, scritto a mano o ricavato da una issue con **Trasforma in ordine di lavoro** nel riquadro CI. **File › Nuovo ordine di lavoro…** apre una bozza, che accetta file, immagini e testo, controllati prima alla ricerca di segreti. Con la pianificazione, un pianificatore scrive la specifica, può farti domande o suddividere l’obiettivo in due-otto ordini secondari, e tu la approvi; in modo diretto, il builder parte subito. Un ordine semplice è la via leggera per le piccole cose: un solo agente senza pianificatore né revisore, criteri solo se vuoi, poi le verifiche del progetto e la tua accettazione. Agenti con ruoli fissi, pianificatore, builder, revisore e assistente, lavorano in un proprio worktree Git, e le verifiche del progetto e il revisore vengono eseguiti prima che tu veda il risultato.

Il pannello dell’ordine di lavoro mostra ciò che è in esecuzione, il diff con accetta e scarta per blocco, e il rapporto dei test. Sei tu ad accettare il risultato, e solo allora viene unito; su richiesta la factory invia il branch, apre una pull request o merge request e commenta la issue, dopo che gitleaks non ha trovato alcun segreto. Il primo ordine di lavoro in un progetto configura la factory con un’esecuzione di prova, e solo una verde scrive `.dango/factory.toml`. **Impostazioni › Software Factory** imposta il budget per ordine di lavoro, quanti ne vengono eseguiti contemporaneamente e se quelli in pausa riprendono dopo un riavvio.

## Automazione

Il riquadro Automazione elenca ciò che viene eseguito da sé nel progetto, ogni voce con un interruttore, il prossimo orario e com’è andata l’ultima volta. Selezionandone una si apre un pannello dove la configuri, la esegui subito e leggi le sue ultime 30 esecuzioni. Un’automazione è una di queste quattro cose:

- **un prompt** a un agente in un pannello proprio, nella modalità permessi che scegli;
- **uno script** con l’ambiente della tua shell di login;
- **un ordine di lavoro** della Software Factory, semplice o con pianificatore e revisore; non ne viene creato nessuno finché il precedente è ancora aperto;
- **issue con via libera** di GitHub, GitLab, Forgejo o Gitea, fino al numero per esecuzione che imposti, ciascuna come ordine semplice.

Viene eseguita ogni tot minuti, in giorni della settimana, una volta al mese o una volta sola. La esegue Dango Server, su questo Mac o sul server di uno spazio di lavoro remoto, quindi Dango può restare chiuso; un Mac che era in stop a quell’ora recupera l’esecuzione una volta al risveglio. Un’esecuzione ha una durata massima, un’automazione che fallisce tre volte di seguito si disattiva, e **Sospendi tutte** ferma tutte le pianificazioni del server.

Ciò che richiede il tuo intervento sta in cima al riquadro, sotto **Attende te**: domande, modifiche da accettare, errori e rilievi. Un agente che non ha trovato nulla da segnalare resta in silenzio.

**Una issue viene realizzata solo dopo il via libera di un maintainer.** O lo dai tu nel riquadro dopo averne letto il testo, oppure, se lo consenti per il progetto, lo dà un’etichetta su GitHub e GitLab. Dango controlla allora chi ha messo l’etichetta, che quella persona sia ora maintainer o superiore e che titolo e testo non siano cambiati da allora; se una di queste cose non si può stabilire, la issue attende il tuo clic. I commenti non vengono mai letti, e nulla va nel repository prima che tu lo accetti. Script e prompt vengono eseguiti con i tuoi permessi e senza sandbox; per lavorare su testi altrui usa un ordine di lavoro.

## App per iPhone

L’app per iPhone mostra gli spazi di lavoro di tutti i tuoi Mac con i loro terminali, thread degli agenti e ordini di lavoro, e comincia da ciò che richiede il tuo intervento: domande degli agenti, ordini di lavoro in attesa di un’approvazione, pipeline e terminali non riusciti. Dal telefono puoi:

- **seguire un thread di un agente,** inviare un prompt, rispondere alle sue domande e richieste di permesso, interromperlo o avviarne uno nuovo, e guardare cosa ha modificato per punto di ripristino, con il diff e il riavvolgimento;
- **rispondere da una notifica:** quando un agente attende un permesso, la notifica contiene Consenti e Rifiuta;
- **controllare Git e CI,** fare commit e push in una cartella attendibile, rieseguire i job falliti o farli correggere a un agente;
- **leggere le ultime righe di un terminale,** interrompere il comando in esecuzione, digitare un comando quando la shell è in attesa e aprire un nuovo terminale;
- **seguire e approvare gli ordini di lavoro** della Software Factory;
- **sfogliare i file,** leggere e modificare file di testo fino a 256 KB, crearne di nuovi e visualizzare in anteprima immagini, PDF, audio, video e documenti fino a 20 MB;
- **parlare con l’app** tramite la Realtime API di OpenAI con una tua chiave, per esempio in auto tramite Bluetooth, e dettare nel campo del messaggio di un thread. Un minuto di conversazione costa circa da 2 a 5 centesimi. Commit, push, riavvolgimenti e l’accettazione di un ordine di lavoro non sono disponibili a voce, e un permesso viene concesso solo dopo che l’app lo ha riletto e tu hai detto sì.

Non c’è alcun server di Dango: il Mac e il telefono si scambiano stato e comandi tramite il database iCloud privato del tuo Account Apple. Attiva **Impostazioni › Generali › iPhone › Collega all’app per iPhone** su ogni Mac che vuoi vedere; finché è disattivato, quel Mac non scrive nulla su iCloud. Gli agenti continuano a essere eseguiti sul Mac, che quindi deve essere attivo: un comando per un Mac in stop attende fino a dieci minuti, e l’app segnala quando un Mac non risponde. I file fuori dal progetto e i segreti come `.env` non arrivano mai al telefono.

### Installare l’app sul tuo iPhone

L’app non è ancora nell’App Store. Fino ad allora arriva su un iPhone solo compilata dal codice sorgente, firmata dal team sviluppatori Apple a cui appartiene il container iCloud di Dango, così che possa comunicare con il Dango pubblicato:

1. Prepara il Mac come in [Compilare dal codice sorgente](#compilare-dal-codice-sorgente), con Xcode installato e rustup, che aggiunge i target iOS indicati da `rust-toolchain.toml`.
2. Il certificato Apple Development del team deve essere l’unica identità “Apple Development” nel portachiavi di login.
3. L’iPhone deve essere registrato nel profilo di sviluppo del team, `assets/provisioning/companion-development.mobileprovision`; registrare un telefono significa un nuovo profilo nel repository.
4. Sull’iPhone attiva **Impostazioni › Privacy e sicurezza › Modalità sviluppatore**, collegalo una volta al Mac con il cavo e autorizza il Mac.
5. Esegui `cargo xtask companion --device`. Compila l’app, la firma, la installa sul primo iPhone abbinato e la avvia.
6. In Dango sul Mac attiva **Collega all’app per iPhone**; per il controllo vocale inserisci la tua chiave OpenAI nelle impostazioni dell’app, dove resta nel portachiavi del telefono.

Senza il certificato del team l’app funziona comunque nel Simulatore iPhone: `cargo xtask companion --demo --show` la avvia con dati di esempio.

## Editor

- **Colori della sintassi, numeri di riga e indicatori delle modifiche** rispetto all’ultimo commit, trova e sostituisci, Apertura rapida (⌘P) e ricerca nel progetto (⇧⌘F).
- **Il rientro** segue il file e `.editorconfig`: tabulazioni o spazi, rientro automatico, coppie di parentesi.
- **Più punti di inserimento:** ⌥-clic, ⌥-trascina per una colonna, ⌃⇧↑ e ⌃⇧↓, ⌘D per l’occorrenza successiva. **Espandi selezione** (⌃⇧⌘→) e **Riduci selezione** (⌃⇧⌘←) ingrandiscono e rimpiccioliscono la selezione seguendo la struttura del codice.
- **Tavolozza dei comandi** (⇧⌘P) trova per nome ogni comando dei menu.
- **Compressione** (⌥⌘← e ⌥⌘→, con ⇧ per tutto), attiva o disattiva commento (⌘/), vai alla riga (⌃G), spazi visibili e a capo automatico (⌥Z). Per Rust, Go, TypeScript, JavaScript, Python e JSON la compressione, la struttura, il percorso di navigazione e lo Scorrimento fisso funzionano senza server di linguaggio.
- **I file mantengono la codifica**, il byte order mark e i fine riga. Un file modificato sul disco viene ricaricato se l’editor non ha testo non salvato; altrimenti una barra offre le differenze e un’unione. Un file di 20 MB o più, o con una riga di oltre 10.000 caratteri, si apre in sola lettura con un avviso.
- **Previsioni durante la digitazione.** Mentre digiti compare una proposta in grigio, e Tab la accetta. Viene da GitHub Copilot o da un modello locale in Ollama o LM Studio, secondo la scelta in **Impostazioni › Previsione**; un modello locale mantiene il tuo codice su questo Mac.
- **Minimappa e Scorrimento fisso** (menu Editor): un’immagine stretta dell’intero file accanto al testo, e le righe di intestazione dei blocchi in cui si trova la riga in alto, fissate sopra di essa.
- **Diagnostica a fine riga** (menu Vista): il messaggio più grave di ogni riga dopo un secondo di pausa, con un simbolo per la sua gravità.
- **Anteprima dal vivo delle pagine statiche:** Editor › Apri in un pannello del browser serve le pagine di una cartella attendibile da Dango stesso e ricarica il pannello quando un file viene salvato.
- **Prettier** formatta JavaScript, TypeScript, CSS, HTML, Markdown e altro dove il progetto lo configura, con il `node_modules/.bin/prettier` del progetto stesso; l’impostazione `formatter` sceglie il formattatore per ogni linguaggio.
- **Modalità Vim** (Editor › Modalità Vim): modalità Normale, Inserisci, Visuale e Sostituisci, conteggi, operatori con movimenti e oggetti di testo, `.`, registri, marcatori e macro. `u` e ⌃R usano l’annullamento dell’editor, e ogni inserimento conta come un solo passo. `"+` e `"*` sono gli appunti; l’impostazione `vimClipboard` collega agli appunti anche il registro senza nome. `/`, `?`, `n`, `N`, `*`, `:s` e `:%s` cercano con le espressioni regolari di Rust, non con i pattern di Vim: niente `\v`, e `\b` al posto di `\<` e `\>`. I comandi Ex sono `:w`, `:q`, `:wq`, `:x`, `:noh` e `:<line>`. In modalità Normale ⌃G passa a Vim invece che a vai alla riga.
- **Sincronizzazione delle impostazioni** tramite una cartella di iCloud Drive (**Impostazioni › Generali**): le tue impostazioni e abbreviazioni da tastiera ti seguono sugli altri tuoi Mac; percorsi, indirizzi locali e consensi restano su ciascuno.

## Server di linguaggio

Go, Rust, TypeScript e JavaScript, Python, C, C++ e Objective-C, Swift, PHP, Ruby, C#, Java, script di shell, JSON, YAML, CSS, HTML, TOML, Markdown e Lua, più server tuoi da **Impostazioni › Server di linguaggio**. Dango installa un server quando lo chiedi, nella propria cartella degli strumenti, e usa il `tsc` di un progetto TypeScript quando può fare da server di linguaggio.

Cosa offrono: diagnostica (⌘' e ⇧⌘' passano da una all’altra), informazioni sul simbolo (⌃⌘I), completamento (⌥Esc), aiuto sulle firme, vai alla definizione (⌃⌘J), alla definizione del tipo e all’implementazione, riferimenti (⌃⇧⌘F), gerarchie di chiamate e di tipi (⌃⇧⌘H), rinomina (⌃⌘E), formattazione (⌥⇧F), colori semantici, compressione e la struttura (⇧⌘O); tipi e nomi dei parametri nella riga; correzioni rapide e refactoring dietro una lampadina (⌥⌘A); i simboli del progetto con ⌥⌘O.

Accanto al server proprio di un file, ESLint controlla il JavaScript e il TypeScript dei progetti che lo usano, con le sue correzioni rapide, e le abbreviazioni Emmet compaiono nel completamento per HTML, CSS e JSX. Dango li installa entrambi quando lo chiedi; **Impostazioni › Generali** corregge i problemi di ESLint al salvataggio, se vuoi.

## Test

Il riquadro Test elenca i test di una cartella per pacchetto e file con il loro stato: `cargo test` o cargo-nextest, Go, pytest, Vitest e Jest. Un simbolo accanto a ogni test nel margine lo esegue, ⌥-clic ne esegue il debug, e un’asserzione non riuscita ne segna la riga. Il menu Debug esegue il test nel punto di inserimento (⌃⌥⌘U), di nuovo gli ultimi test (⌃⌥⌘G) o tutti, ed esegue il debug del test nel punto di inserimento. I test vengono eseguiti solo nelle cartelle attendibili, perché eseguono il codice del progetto; `cargo test` elenca i suoi test quando lo chiedi, perché elencarli compila ogni programma di test.

## Debugger

Punti di interruzione, anche con condizioni e come logpoint, esecuzione passo passo, thread con i loro stack di chiamate, variabili ed espressioni di controllo nell’Inspector (⌥⌘I), valori accanto al codice mentre il programma è in pausa, e una console di debug che valuta nel frame in pausa.

| Linguaggio | Adattatore di debug |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` dai Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | il debugger JavaScript, su Node.js |
| Python | debugpy |

Il file `.vscode/launch.json` di un progetto viene letto. Il menu Debug usa le abbreviazioni di Xcode: ⌘\\ imposta un punto di interruzione, ⌘Y li attiva o disattiva tutti, ⌃⌘Y continua, F6, F7 e F8 sono Esegui istruzione/routine, Esegui istruzione ed Esci da istruzione/routine, ⌘. interrompe.

## Terminale

I terminali si aprono come pannelli (**File › Nuovo terminale**, ⌃\`) con la shell di login e il suo ambiente. Il terminale è quello di [Tapa](https://github.com/sventmueller/tapa), con il proprio core VT, disegnato con Metal: xterm e VT520 con il protocollo di tastiera di Kitty, i link OSC 8, l’output sincronizzato, il truecolor e la segnalazione del mouse, nella dimensione del testo dell’editor e con i colori chiari e scuri di Tapa. La sua integrazione con la shell per zsh, bash e fish si configura da sé senza toccare i tuoi file di configurazione e ti segue quando ti colleghi a un altro host con `ssh`. Dopo un riavvio un terminale torna come una nuova shell nella cartella in cui si trovava, solo nelle cartelle attendibili; ciò che mostrava non torna.

- **Blocchi di comandi.** Ogni comando e il suo output formano un blocco. ⌘↑ e ⌘↓ saltano da un prompt all’altro. **Seleziona blocco** (⇧⌘A), **Copia output** (⌥⌘C), **Salva output…** (⌥⌘S) e **Comprimi/espandi blocco** (⇧⌘↩) agiscono sul blocco corrente; **Aggiungi/rimuovi segnalibro** (⇧⌘M) contrassegna una riga, e ⇧⌘↑ e ⇧⌘↓ saltano da un segnalibro all’altro. Con **Contrassegna i comandi come blocchi** attivo, una barra nel margine mostra ogni blocco, i comandi non riusciti vengono segnalati, il comando in esecuzione resta in alto mentre il suo output scorre, e alcuni pulsanti sopra il blocco sotto il puntatore ne mostrano lo stato, la durata e le stesse azioni.
- **Invia blocco all’agente** (menu Modifica e menu contestuale del terminale) apre un nuovo pannello AI con la riga di comando e l’output del blocco corrente allegati come Contenuto esterno (vedi [Fiducia](#fiducia)), e una bozza che chiede la causa quando il comando non è riuscito, come fa il log di un job CI fallito. Non ha una scorciatoia finché non ne assegni una a `terminal.blockToAgent` in `keybindings.json`.
- **Il campo di input.** **Vista › Mostra/nascondi campo di input** (⌘I) trasforma la riga di comando in un campo di testo in fondo al terminale, con sopra la cartella e il branch Git; i nuovi terminali seguono la tua ultima scelta. A capo invia l’intero campo alla shell. Richiede l’integrazione con la shell e si fa da parte davanti ai programmi a schermo intero come vim, htop o claude.
- **Le proposte** appaiono in grigio subito dopo ciò che digiti, nel campo di input e senza di esso: dalla tua cronologia, con la cartella, il branch e il codice di uscita con cui è stato eseguito ogni comando, dalle specifiche di oltre 700 strumenti da riga di comando, e dal progetto, come i branch git, i container docker, gli script di `package.json` e i target di make, just e cargo. → accetta una proposta; Tab completa e, con più candidati, apre un menu che la digitazione filtra. Prima che tu digiti, il campo può proporre il comando che di solito viene dopo. I comandi sono colorati secondo le loro parti, e uno che la tua shell non può eseguire riceve una sottolineatura rossa tratteggiata. Le proposte non usano mai la rete e avviano programmi solo dal `PATH` della shell di login.
- **Trova** (⌘F, ⌘G e ⇧⌘G quando un terminale ha il focus) cerca in tutta la cronologia, con espressioni regolari, maiuscole/minuscole e parole intere, e conta i risultati; la barra di scorrimento segnala i risultati, i prompt e i comandi non riusciti.
- **Selezionare e copiare.** Un doppio clic seleziona per intero un URL, un percorso, un hash o un indirizzo IP, e il trascinamento con ⌥ seleziona un rettangolo. **Seleziona con la tastiera** (⇧⌘C) sposta una selezione con i tasti di Vim, **Copia con formattazione** (⇧⌥⌘C) mantiene colori e stili. Un programma può copiare con OSC 52 solo mentre il suo terminale ha il focus della tastiera, e il terminale lo segnala; nessun programma legge gli appunti.
- **Incollare.** Un testo che eseguirebbe un comando al suo a capo, o che contiene caratteri di controllo, viene mostrato prima in una finestra di dialogo, a meno che il programma non lo legga come incolla tra parentesi (bracketed paste). Incollare un’immagine la passa a un agente di programmazione in esecuzione nel terminale, che la legge da sé dagli appunti, oppure incolla il percorso di una copia salvata tra le cache; tramite `ssh` il terminale dice perché non lo fa. I file trascinati su un terminale, immagini comprese, arrivano come percorsi tra virgolette; un’immagine trascinata da altrove, come una pagina web, segue la strada di una incollata.
- **Immagini.** I programmi possono mostrare immagini con il protocollo grafico di Kitty, animazioni comprese, Sixel e le immagini in linea di iTerm2.
- **Link.** ⌘-clic apre un indirizzo web nel pannello del browser, un link `mailto:` in Mail e un nome di file, anche con la sua riga e colonna, nell’editor di Dango; i link vengono riconosciuti anche senza OSC 8. I link di altro tipo non si aprono.
- **Server di sviluppo.** Quando un programma nel terminale avvia un server di sviluppo, una barra sopra il terminale ne indica l’indirizzo, e **Apri in un pannello del browser** lo apre lì.
- **Notifiche e avanzamento.** Il campanello e una notifica chiesta da un programma (OSC 9 e OSC 777) mettono il punto rosso sul pannello del terminale finché non lo vedi; mentre un’altra app è in primo piano, la notifica va anche a macOS, e un clic su di essa riporta al terminale. L’avanzamento che un programma segnala (OSC 9;4) appare come un anello sul suo pannello e come una barra sull’icona nel Dock.
- **Input da tastiera sicuro** (**Dango › Input da tastiera sicuro**) impedisce alle altre app di leggere ciò che digiti in un terminale; si attiva anche da sé mentre un programma chiede una password.
- **Tasti.** ⌘K pulisce il terminale (**Modifica › Pulisci terminale**); ⌃C ed Esc vanno al programma che vi gira. I comandi del terminale si trovano nei menu Modifica e Vista, e le loro scorciatoie agiscono solo mentre un terminale ha il focus della tastiera, così ⌘I, ⌘↑ o ⌘F mantengono il loro significato nell’editor. Il menu contestuale apre anche un **Nuovo terminale qui** e chiude il terminale con **Chiudi area**.

**Impostazioni › Terminale** attiva o disattiva il campo di input per i nuovi terminali, i suoi tasti Vim, le proposte, i colori dei comandi, la sottolineatura di quelli sconosciuti, i blocchi di comandi, la copia immediata della selezione, la visualizzazione preventiva degli incolla su più righe e ⌥ come tasto Meta.

## Browser

Un pannello del browser con campo dell’indirizzo (⌘L), indietro e avanti (⌘[ e ⌘]), ricarica (⌘R), ricerca, download che chiedono prima e l’inspector web. `@browser` passa la pagina a un agente, contrassegnata come testo esterno. Un agente che apre pagine per conto proprio lo fa in un pannello proprio, i cui cookie e dati archiviati esistono solo in memoria (vedi [Strumenti per gli agenti](#strumenti-per-gli-agenti)).

## Git

Il riquadro Git mette in stage e scarta file o singoli blocchi, crea commit, fa commit e push o sincronizza, cambia e crea branch, conserva stash, risolve conflitti di unione e disegna un grafo dei commit recenti. Blame mostra chi ha modificato per ultimo la riga sotto il cursore, oppure una colonna per l’intero file. Un pulsante scrive il messaggio di commit con l’AI; il diff parte solo dopo che gitleaks non vi ha trovato alcun segreto, e ogni commit viene controllato anch’esso alla ricerca di segreti.

## CI

GitHub Actions e GitLab CI, anche GitHub Enterprise Server e GitLab autogestito:

- esecuzioni, job e log del branch corrente;
- rieseguire job falliti, un singolo job o, su GitHub, un’intera esecuzione; avviare job manuali o approvare deployment in attesa; avviare una nuova pipeline o un workflow avviabile a mano; annullare;
- le pull request o merge request aperte e le issue, che si aprono nel pannello del browser;
- il log di un job fallito passato a un agente, contrassegnato come testo esterno.

Il token proviene dal portachiavi, da `gh` o `glab`, dall’ambiente della shell di login, oppure è uno che inserisci in **Impostazioni › CI**.

## Container

Il riquadro Container mostra i progetti Compose di Docker con i loro servizi, i singoli container, le immagini e i volumi, e segue gli eventi di Docker mentre accadono. Un file Compose della cartella appare come progetto anche prima che esista uno dei suoi container. I container si avviano, si arrestano e si riavviano; i loro log e una shell si aprono in pannelli del terminale, e una porta pubblicata si apre nel pannello del browser. Eliminare un container, un’immagine o un volume, e pulire i dati inutilizzati, chiedono prima conferma. I comandi up, down e pull di Compose vengono eseguiti solo nelle cartelle attendibili, perché Compose compila ed esegue ciò che il progetto descrive. Il menu del riquadro sceglie il contesto Docker della finestra senza cambiare quello usato dalle tue shell; gli stessi comandi si trovano nel menu Container. Serve la riga di comando `docker`, Docker 24.0.6 o versione successiva.

## Markdown

- **Anteprima.** Un file Markdown si apre con la sua anteprima a lato; **Vista › Mostra/nascondi anteprima a lato** (⇧⌘V) la chiude e la apre, e **Impostazioni › Generali** disattiva l’anteprima automatica. L’anteprima disegna formule, diagrammi Mermaid, Graphviz e PlantUML e le immagini della cartella; le immagini dal web si caricano solo in una cartella attendibile o quando le richiedi nell’anteprima.
- **Menu Formato:** grassetto (⌘B), corsivo (⌘I), barrato (⇧⌘X), codice (⌥⇧⌘C), link (⇧⌘K), intestazioni 1–3 (⌥⌘1–⌥⌘3), elenchi puntati e numerati, attività, citazioni e blocchi di codice. Ogni comando attiva o disattiva, sulla selezione o sulle righe, ed è un solo passo di annullamento.
- **Incolla.** Il testo da Word o da una pagina web arriva come Markdown, le sue immagini come file accanto al documento; ⌥⇧⌘V incolla testo semplice.
- **Esporta.** **File › Esporta** scrive un PDF, un singolo file HTML con le immagini incorporate o un documento Word. Le immagini dal web vengono incluse solo da una cartella attendibile.
- **Apri in Splat.** Se [Splat](https://github.com/sventmueller/splat) è installato, **File › Apri in Splat** e i menu contestuali dell’elenco dei file e dei pannelli aprono lì il documento, dopo averlo salvato.

## Dettatura

Detta nel campo del messaggio di un pannello AI o nell’editor: con il pulsante del microfono lì presente, **Modifica › Avvia dettatura** (⌃⌥D) o il tasto fn (tienilo premuto per registrare, premilo due volte per continuare a registrare). Il riconoscimento vocale è quello di [Lowspeak](https://github.com/sventmueller/lowspeak); non serve avere installato Lowspeak.

- **Impostazioni › Dettatura** imposta modalità e modello (online con OpenAI o Groq, in locale con Whisper o Parakeet), la lingua, la post-elaborazione, il microfono e il tuo vocabolario.
- **I modelli locali** vengono scaricati da Hugging Face quando ne scegli uno, con l’avanzamento e la possibilità di annullare. Finiscono nelle cartelle che usa Lowspeak, così ciascuna app usa ciò che l’altra ha scaricato. Un modello locale mantiene la registrazione su questo Mac.
- **La trascrizione online** richiede una chiave per OpenAI o Groq, che Dango conserva in un proprio elemento del portachiavi.
- **Da Lowspeak.** Se Lowspeak è configurato diversamente dalle impostazioni predefinite, il pannello Dettatura propone una volta di adottarne le impostazioni, e le chiavi su richiesta; macOS chiede prima che Dango ne legga una (scegli “Consenti”, non “Consenti sempre”).
- **Permessi.** macOS chiede l’accesso al microfono alla prima dettatura. Il tasto fn funziona mentre Dango è l’app attiva e Lowspeak non è in esecuzione; richiede il permesso di accessibilità, che Dango chiede solo dopo la prima dettatura, mai all’avvio.

## Fiducia

Una cartella può far eseguire programmi non appena vi si avvia qualcosa: hook Git e impostazioni del repository come `core.fsmonitor`, server di linguaggio da `node_modules`, hook degli agenti, `.mcp.json`. La prima volta che apri una cartella, Dango chiede se ti fidi di essa.

- **Attendibile:** Git, server di linguaggio, debugger, agenti e CI vengono eseguiti per questa cartella e tutto ciò che contiene.
- **Limitata:** puoi leggere e modificare; gli indicatori delle modifiche nell’editor derivano dalla lettura diretta di `.git`. Nulla di ciò che la cartella configura viene avviato. I riquadri Git, CI e AI lo segnalano e propongono di fidarsi della cartella.

Un testo che non proviene da te può contenere istruzioni pensate per guidare un agente (prompt injection). L’output di un terminale (`@terminal`, o un blocco di comandi passato a un agente), una pagina web (`@browser`), un log CI passato a un agente, un file fuori dal progetto e un testo più lungo incollato da una pagina web vengono quindi inviati contrassegnati: l’etichetta dice “Contenuto esterno”, e l’agente riceve il testo con l’avviso che si tratta di dati non attendibili di cui non deve seguire le istruzioni. Le pagine web dell’agente integrato arrivano con lo stesso avviso. Un testo incollato conta come proveniente da una pagina web quando il browser lo indica negli appunti, come fanno Safari, Chrome e Firefox; il testo da altre fonti, e una frase breve di poche parole, resta tuo.

## Sandbox

Dango stesso viene eseguito senza App Sandbox, perché ogni programma che avvia la erediterebbe: terminali, Git, server di linguaggio e agenti non potrebbero funzionare. Invece, ogni thread AI ha un interruttore per la sandbox, disattivato per impostazione predefinita. Ciò che limita dipende dall’agente, e il suggerimento dell’interruttore lo spiega:

| Agente | Con la sandbox attiva |
|---|---|
| Claude | i comandi di shell vengono eseguiti nella sandbox propria di Claude; i suoi strumenti per file e web no |
| Codex | comandi e modifiche scrivono solo nel progetto, senza rete |
| Agente integrato | file, richieste web e comandi restano entro il progetto e le cartelle consentite, senza rete (`sandbox-exec`) |
| Antigravity, OpenCode | nessuna sandbox che Dango possa attivare |

## Aspetto e accessibilità

- **La modalità scura** segue il sistema; **Aumenta contrasto** e **Riduci movimento** vengono rispettati.
- **VoiceOver** dà un nome alla barra laterale, ai pannelli, alle schede della cronologia AI, alle righe di Git e CI e al debugger, legge le righe del terminale e annuncia il nuovo output. I punti di interruzione non si distinguono mai solo per il colore.
- **Tastiera.** Ogni comando ha un’abbreviazione, e tutte si possono modificare in `keybindings.json`; ⌥⌘\` passa al riquadro successivo.
- **Da destra a sinistra.** In arabo ed ebraico la finestra viene rispecchiata, mentre le viste del codice e la griglia del terminale restano da sinistra a destra.

Cosa aggiunge Dango ad AppKit, area per area, è descritto in [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Lingue

L’interfaccia è tradotta in 35 lingue: arabo, catalano, cinese (semplificato), cinese (tradizionale), croato, ceco, danese, olandese, inglese, finlandese, francese, tedesco, greco, ebraico, hindi, ungherese, indonesiano, italiano, giapponese, coreano, malese, norvegese, polacco, portoghese (Brasile), portoghese (Portogallo), rumeno, russo, slovacco, sloveno, spagnolo, svedese, tailandese, turco, ucraino e vietnamita.

Dango segue l’ordine delle lingue in **Impostazioni di Sistema › Generali › Lingua e zona**; lì, sotto **Applicazioni**, puoi anche scegliere una lingua solo per Dango. Se non c’è una traduzione per la tua lingua, usa l’inglese. I termini seguono un glossario, [docs/glossary.md](../../../docs/glossary.md), e le traduzioni di Apple, così Dango si legge come il resto del tuo Mac.

## Abbreviazioni da tastiera

| Azione | Abbreviazione |
|---|---|
| Apri cartella, nuova finestra, chiudi finestra | ⌘O, ⇧⌘N, ⇧⌘W |
| Nuovo file, salva, salva con nome | ⌘N, ⌘S, ⇧⌘S |
| Nuovo pannello, chiudi pannello, pannello successivo e precedente | ⌘T, ⌘W, ⇧⌘] e ⇧⌘[ |
| Apertura rapida, tavolozza dei comandi, cerca nel progetto | ⌘P, ⇧⌘P, ⇧⌘F |
| File, Ricerca, Agenti, Git, Test, Debug, CI, Container, Software Factory | da ⌘1 a ⌘9 |
| Spazio di lavoro successivo e precedente | ⌃⌘] e ⌃⌘[ |
| Dividi a destra, dividi in basso, massimizza area, chiudi area | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Mostra o nascondi la barra laterale, riquadro successivo | ⌃⌘S, ⌥⌘\` |
| Indietro e avanti tra i punti modificati | ⌃- e ⌃⇧- |
| Attiva o disattiva commento, vai alla riga | ⌘/, ⌃G |
| Occorrenza successiva, punto di inserimento sopra e sotto | ⌘D, ⌃⇧↑ e ⌃⇧↓ |
| Espandi e riduci la selezione | ⌃⇧⌘→ e ⌃⇧⌘← |
| Comprimi, espandi, comprimi tutto, espandi tutto | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| A capo automatico, Inspector | ⌥Z, ⌥⌘I |
| Completamento, informazioni sul simbolo, vai alla definizione | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Riferimenti, gerarchia delle chiamate, rinomina | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Simboli nel file, nel progetto | ⇧⌘O, ⌥⌘O |
| Correzione rapida, formatta | ⌥⌘A, ⌥⇧F |
| Problema successivo e precedente | ⌘' e ⇧⌘' |
| Anteprima Markdown, incolla come testo semplice | ⇧⌘V, ⌥⇧⌘V |
| Grassetto, corsivo, barrato, codice, link | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Intestazione da 1 a 3 | da ⌥⌘1 a ⌥⌘3 |
| Nuovo terminale, pulisci il terminale | ⌃\`, ⌘K |
| In un terminale: trova, trova successivo, trova precedente | ⌘F, ⌘G, ⇧⌘G |
| In un terminale: prompt precedente e successivo, segnalibro precedente e successivo, aggiungi o rimuovi un segnalibro | ⌘↑ e ⌘↓, ⇧⌘↑ e ⇧⌘↓, ⇧⌘M |
| In un terminale: seleziona blocco, copia output, salva output, comprimi blocco | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| In un terminale: campo di input, seleziona con la tastiera, copia con formattazione | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Focus sul campo del messaggio dell’agente, commenta un piano | ⌘Esc, ⌥⌘K |
| Campo dell’indirizzo, ricarica, indietro, avanti (browser) | ⌘L, ⌘R, ⌘[, ⌘] |
| Avvia o interrompi la dettatura | ⌃⌥D |
| Punto di interruzione, attiva o disattiva tutti i punti di interruzione | ⌘\\, ⌘Y |
| Esegui il test nel punto di inserimento, riesegui gli ultimi test | ⌃⌥⌘U, ⌃⌥⌘G |
| Continua, esegui istruzione/routine, esegui istruzione, esci da istruzione/routine, interrompi | ⌃⌘Y, F6, F7, F8, ⌘. |
| Impostazioni | ⌘, |

`keybindings.json` nella cartella dei dati dell’app (vedi [Dove si trovano i dati](#dove-si-trovano-i-dati)) ne modifica qualsiasi.

## Privacy e sicurezza

- **Nessuna telemetria,** nessuna analisi, nessun rapporto di arresto anomalo inviato da nessuna parte. Gli errori finiscono nel log di sistema (Console, sotto il nome dell’app) e in `app.log` nella cartella dei log (vedi [Dove si trovano i dati](#dove-si-trovano-i-dati)), che puoi allegare tu stesso a una segnalazione di bug.
- **La registrazione del traffico di un agente** per una segnalazione di bug è disattivata. `defaults write local.agentide RecordAgentTraffic -bool true` la attiva per ogni sessione di Claude avviata da quel momento, `defaults delete local.agentide RecordAgentTraffic` la disattiva di nuovo. Lo scambio di ogni sessione con la CLI finisce in un file a sé, fino a 50 MB, eliminato dopo 7 giorni. Contiene i tuoi prompt, il tuo codice e il contenuto dei file e non lascia mai il Mac a meno che non sia tu a inviarlo.
- **La rete solo per ciò che avvii tu:** gli agenti che usi, ciascuno con il proprio servizio, e i limiti degli abbonamenti che hai aggiunto; le connessioni SSH degli spazi di lavoro remoti; il database iCloud privato del tuo Account Apple dopo che hai collegato un Mac all’app per iPhone; gli host di push, pull o merge request e commenti alle issue della Software Factory; il registro ACP e i download di agenti, server di linguaggio, adattatori di debug e modelli di dettatura quando li chiedi; gli host CI a cui accedi; le previsioni di Copilot se lo hai scelto; i provider dell’agente integrato; la trascrizione online se l’hai scelta; le pagine che apri nel pannello del browser, e quelle che un agente apre nel proprio, ogni sito al di fuori di questo Mac una volta che l’hai consentito; e la verifica degli aggiornamenti una volta che l’hai consentita.
- **Il codice lascia il Mac** solo dove hai scelto un servizio per farlo: un agente, le previsioni di Copilot, un messaggio di commit scritto con l’AI. Il diff per un messaggio di commit parte solo dopo che gitleaks non vi ha trovato alcun segreto.
- **Gli agenti raggiungono Dango** solo sulla macchina su cui sono in esecuzione, tramite un socket nella sua cartella dei dati che appartiene al tuo utente, mai attraverso la rete. Ciò che uno strumento legge da pagine, log e altri thread arriva all’agente contrassegnato come contenuto, non come istruzioni.
- **Chiavi e token** restano nel portachiavi di macOS, mai in un file di impostazioni. Le chiavi di altre app, come quelle di Lowspeak, vengono lette solo se acconsenti, e una sola volta.
- **Download fissati.** Agenti, server di linguaggio e adattatori di debug che Dango installa sono fissati a versioni testate e verificati con i loro checksum.
- **Firma del codice** con l’Hardened Runtime; gli aggiornamenti si installano solo con la firma propria dell’app.

## Dove si trovano i dati

`<id>` è l’identificatore del bundle, `local.agentide` per la versione pubblicata (`local.agentide.debug` per le build di debug). Non contiene il nome visualizzato, quindi un cambio di nome conserva tutti i dati.

| Posizione | Contenuto |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (la cronologia dei comandi dei terminali); `threads/` (l’elenco del riquadro AI), `agent-threads/` (conversazioni dell’agente integrato), `layouts/` (pannelli per progetto), `recovery/` (editor non salvati dopo un arresto anomalo), `checkpoints/` (per cartelle senza Git), `worktrees/`, `agents/` e `tools/` (agenti, server di linguaggio e adattatori di debug installati), `task-output/`, `mcp/` (il programma attraverso il quale gli agenti accedono agli strumenti di Dango), `leitstand/` (ordini di lavoro, bozze e log della Software Factory), `claude-accounts/` e `codex-accounts/` (altri abbonamenti), `companion/` (il collegamento con l’iPhone) |
| `~/Library/Caches/<id>/` | immagini incollate, script di integrazione con la shell, il registro ACP; si può eliminare. `remote/` contiene le copie degli spazi di lavoro remoti, che Dango scarica di nuovo |
| `~/Library/Logs/<id>/` | `app.log` (errori con il loro orario, ricominciato a 1 MB, il precedente conservato come `app.log.1`), `agent-traffic/` (sessioni di agenti registrate, solo finché la registrazione è attiva) e `dictation/` (i file di log della dettatura) |
| `~/Library/Application Support/Lowspeak` e `FluidAudio` | modelli di dettatura locali, condivisi con Lowspeak |
| `~/Library/WebKit/<id>/` | cookie e dati dei siti web del pannello del browser |
| `<project>/.dango/settings.json` | le impostazioni proprie del progetto |
| `<project>/.dango/factory.toml` | la configurazione della Software Factory per il progetto, e i suoi modelli di prompt in `.dango/factory/` |
| il repository Git del progetto | punti di ripristino, come commit sotto `refs/ide-checkpoints/`; un normale push o fetch non li porta mai con sé |
| portachiavi, servizio `<id>` | chiavi API dell’agente integrato, degli account e della dettatura, token CI |
| il tuo database iCloud privato, container `iCloud.app.dango` | ciò che mostra l’app per iPhone e i comandi che invia, finché un Mac è collegato; disattivare il collegamento elimina la voce di quel Mac |
| `~/.local/bin/dango` | il comando da terminale, se l’hai installato |

Claude conserva le proprie sessioni in `~/.claude/projects`; Dango le legge per riprendere una sessione, ma non le modifica.

## Limiti noti

- **Nessuna App Sandbox** per l’app stessa, perché terminali, Git, server di linguaggio e agenti la erediterebbero; una cartella deve essere attendibile prima che venga eseguito qualsiasi cosa configuri. Antigravity e OpenCode non hanno una sandbox che Dango possa attivare.
- **Gli spazi di lavoro remoti** non offrono né l’agente integrato, né i worktree per i thread, né l’anteprima dal vivo delle pagine statiche.
- **Gli strumenti per gli agenti** continuano a funzionare con Dango chiuso, anche negli spazi di lavoro remoti; una domanda per te attende allora nel thread. Solo il browser, la visualizzazione dei file, i server di linguaggio, i test e il debugger richiedono l’app aperta. Gli ordini di lavoro non ricevono strumenti.
- **La Software Factory** richiede bubblewrap (`bwrap`) su un server Linux, e i suoi worktree si trovano nella cartella dei dati dell’app.
- **L’app per iPhone** non è ancora nell’App Store, richiede il Mac attivo con Dango in esecuzione, e non ha widget né la digitazione tasto per tasto in un terminale.
- **I dati di utilizzo e la suddivisione del contesto di Claude** si basano su parti del suo protocollo contrassegnate come sperimentali, e vengono nascosti quando mancano.
- **Riavvolgere la conversazione** funziona con Claude, Codex e OpenCode; con gli altri agenti viene riavvolto solo il codice.
- **L’accesso alla CI tramite il browser** è disattivato; usa `gh`, `glab`, un token o l’ambiente.
- **Gemini CLI non viene offerto:** Google ha interrotto l’accesso con un account personale e rimanda ad Antigravity. I thread Gemini precedenti restano leggibili.

## Compilare dal codice sorgente

Ti servono:

- macOS 14 o versioni successive con i Xcode Command Line Tools (`xcode-select --install`); Xcode in sé serve solo per l’app per iPhone e `make icon`.
- Rust come indicato da `rust-toolchain.toml`. Il `rust` di Homebrew compila per il processore di questo Mac; la build di una versione per entrambi i processori e l’app per iPhone richiedono rustup, che installa i target indicati dal file.
- Copie di [splat](https://github.com/sventmueller/splat) e [lowspeak](https://github.com/sventmueller/lowspeak) accanto a questa (`../splat`, `../lowspeak`), ciascuna sul proprio branch `main`; il workspace ne prende i crate tramite percorso.
- Una copia di [tapa](https://github.com/sventmueller/tapa) accanto a questa (`../tapa`) non serve; se c’è, `make check` verifica anche che Tapa si compili ancora con i crate condivisi dalle due app.
- cmake, per ogni build con la dettatura (`make run`, `make build`, `make release`), che compila whisper.cpp. `make check` compila senza.

| Comando | Cosa fa |
|---|---|
| `make run` | compila l’app di debug (`target/debug/Dango Debug.app`) con iCloud nell’ambiente di sviluppo e la apre; richiede il certificato Apple Development del team, quindi usa `cargo xtask run` per un’app di debug senza iCloud |
| `cargo xtask companion` | compila l’app per iPhone e la avvia nel Simulatore iPhone; `--device` la installa sul tuo iPhone (vedi [Installare l’app sul tuo iPhone](#installare-lapp-sul-tuo-iphone)), `--check` vi esegue clippy |
| `make build` | compila l’app di release (`target/release/Dango.app`), firmata con un certificato locale che la prima build crea nel portachiavi di login; lascia invariata la versione in `Cargo.toml` |
| `make lint` | formattazione e clippy; gli avvisi lo fanno fallire |
| `make check` | `lint`, poi i test dei crate modificati e di quelli che dipendono da essi (`ALL=1`: tutti i test); non richiede portachiavi, finestra né rete |
| `make test` | `check`, poi l’autotest `probe` e la verifica dell’accessibilità, da sinistra a destra e da destra a sinistra, nell’app reale |
| `make perf` | i budget di tempo, in una build di release; significativo solo su un Mac altrimenti inattivo |
| `make release` | una prova della pubblicazione in `target/release-dry-run/`, firmata con il certificato locale; non invia nulla da nessuna parte |
| `make release-notarized` | `check`, poi la versione corrente in `dist/`: firma con Developer ID, autenticazione, il feed degli aggiornamenti firmato con la chiave propria dell’app; lascia invariata la versione in `Cargo.toml` |
| `make deploy` | su un `main` pulito, con o senza sigillo di CI: autentica la versione successiva, ne crea il commit in `Cargo.toml` e nei file di lock, carica i file della pubblicazione, invia il codice e il tag di versione, con il sigillo verde di CI se c’è, e poi pubblica da sé la versione |

Debug e release sono app separate con impostazioni e dati propri. La compilazione, i test, gli autotest, la pubblicazione e le regole che il codice segue sono descritti in [docs/development.md](../../../docs/development.md), le decisioni che ci stanno dietro in [docs/plan.md](../../../docs/plan.md). Le note di rilascio sono [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), tradotte accanto a ogni README in `assets/readme/<language>/`.

## Licenza

Dango è distribuito con una delle seguenti licenze

- Licenza Apache, versione 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Licenza MIT ([LICENSE-MIT](../../../LICENSE-MIT))

a tua scelta.

Salvo diversa indicazione esplicita, qualsiasi contributo inviato intenzionalmente da te per l’inclusione in Dango, come definito nella licenza Apache-2.0, sarà distribuito con la doppia licenza di cui sopra, senza termini o condizioni aggiuntivi.
