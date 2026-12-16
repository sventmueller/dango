## Spații de lucru pe servere
- Fiecare spațiu de lucru se află acum pe exact un server, al Mac-ului dumneavoastră sau o gazdă Linux, iar fiecare client afișează lista acelui server: conectați aplicația pentru Mac sau aplicația pentru iPhone la un server și spațiile sale de lucru sunt acolo, fără să le adăugați din nou.
- Aplicația pentru Mac și aplicația pentru iPhone creează și elimină amândouă spații de lucru pe un server. Eliminarea unuia nu îi șterge niciodată dosarul; dacă în el mai rulează terminale sau agenți, Dango îi numește și vă întreabă înainte să îi oprească.
- Adăugarea unui server și crearea unui spațiu de lucru sunt acum pași separați, astfel încât un server poate începe gol. Pe iPhone, un spațiu de lucru nou alege un dosar din dosarul de pornire al serverului, poate crea unul nou și cere Face ID sau codul dumneavoastră înainte de a avea încredere în el.
- Pe Linux, `ide-server workspace list|add|remove|rename|trust` face același lucru din linia de comandă.
- Spațiile de lucru existente, dosarele de încredere și aranjamentele ferestrelor sunt preluate la prima pornire.
- În bara laterală, un spațiu de lucru la distanță își afișează adresa ca `ssh://account:folder` în locul comutatorului de conexiune, cu portocaliu cât timp este deconectat și cu roșu când conexiunea a eșuat; Reconectare, Deconectare și Editare conexiune se află în meniul său contextual.

## iPhone
- PDF-urile, imaginile, documentele Office și celelalte fișiere pe care iPhone-ul le previzualizează se deschid din nou pentru spațiile de lucru de pe un server la care iPhone-ul ajunge direct; înainte veneau doar prin iCloud, pe care un server Linux nu îl folosește.

## Agenți
- După fiecare tură a agentului propriu al lui Dango, fila IA afișează „Fișiere modificate: N · Evaluați”: păstrați sau renunțați la fiecare modificare, anulați o renunțare și editați o parte pe loc cu un dublu clic.
- Agentul lui Dango nu mai poate scrie în `.git` și nici citi datele de autentificare stocate, nici măcar cu toate permisiunile acordate, și refuză comenzile care ar șterge dosarul de pornire, proiectul sau discul.
- O comandă shell a agentului lui Dango poate cere acces la rețea sau dosare suplimentare cu drept de scriere pentru acea singură comandă; o permiteți o dată, pentru conversație sau deloc.
- Agentul lui Dango editează mai fiabil: mai multe înlocuiri într-un singur pas, potrivire tolerantă a indentării și o eroare clară când fișierul s-a modificat de când l-a citit. De asemenea, găsește definiții și referințe, redenumește simboluri și aplică acțiuni de cod prin serverele de limbaj.
- Verificat cu Claude Code 2.1.348 și Codex 0.178.0.

## Editor
- Marginea afișează modificările pregătite pentru commit și cele nepregătite în două nuanțe, iar fereastra sa popover pregătește pentru commit, anulează pregătirea sau restaurează o modificare.
- Un nou panou Probleme adună diagnosticele serverelor de limbaj și erorile găsite în ieșirea terminalului, pe fișiere, filtrabile după severitate și sursă.
- Aparițiile simbolului de sub cursor sunt evidențiate, citirile și scrierile în două nuanțe, iar code lens-urile apar deasupra definițiilor.
- Redenumirea unui fișier în arborele de fișiere actualizează importurile care se referă la el, acolo unde serverul de limbaj permite acest lucru.
- Copiați un link către linia curentă sau către un commit pentru GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps și sourcehut.
- Modul Vim cunoaște funcțiile, clasele, comentariile și indentarea ca obiecte text.
- Sarcini personalizate cu variabile din `tasks.json` în proiect sau pentru toate proiectele, cu Rulați sarcina și Rulați din nou ultima sarcină; `.vscode/tasks.json` poate fi importat.
- Depanatorul modifică variabile cât timp este întrerupt și completează intrarea în consola sa, acolo unde adaptorul permite acest lucru.

## Git
- Push, pull și fetch cer o parolă sau o frază de acces într-o foaie când Git are nevoie de una și pot păstra o parolă HTTPS în portchei.
- Când s-au modificat mai puțin de 500 de fișiere, Git citește starea doar a acelor fișiere, ceea ce menține depozitele mari receptive.

## Proiecte
- În dosarele de încredere, Dango încarcă mediul din `direnv` (`.envrc`) și `mise` (`mise.toml`) pentru terminale, sarcini și serverele de limbaj.
- Când nu este instalată nicio versiune potrivită de Node, Dango se oferă să descarce o versiune LTS verificată pentru serverele de limbaj JavaScript și TypeScript și pentru depanator.

## Fiabilitate
- Dango observă când se blochează sau s-a închis neașteptat, notează acest lucru în jurnalul său și oferă un raport la următoarea pornire; totul rămâne pe Mac-ul dumneavoastră.
- Ieșirea nu mai așteaptă în spatele unui mesaj de eroare despre un spațiu de lucru care apare în timp ce Dango se închide.
- Anularea unei redenumiri în mai multe fișiere imediat după aceasta restabilește și fișierele care nu sunt deschise.
- Terminalul nu mai încetează să deseneze când mai multe ferestre își cer fontul în același moment.
- Comenzile redenumite din propriile dumneavoastră scurtături de taste sunt preluate automat.
- După ce un dublu clic în arborele de fișiere deschide un fișier, clicul următor nu se mai pierde: filele cu PDF-uri, documente Word și arhive se închid din nou la primul clic pe butonul de închidere.
