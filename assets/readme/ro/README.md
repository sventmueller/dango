<p><img src="../../readme-icon.png" alt="Pictograma Dango" width="147" height="147"></p>

# Dango

**Editorul nativ pentru macOS pentru lucrul cu agenți de programare.**

Dango aduce codul, agenții care îl modifică și tot ce îi înconjoară într-o singură fereastră, în care fiecare proiect este un spațiu de lucru în bara laterală, pe acest Mac sau pe un server prin SSH: un editor cu servere de limbaj și predicții în timp ce tastați, terminale, un browser, Git, CI, un depanator și conversații IA cu Claude, Codex, Antigravity, OpenCode sau un agent integrat în aplicație. Software Factory transformă un obiectiv într-un ordin de lucru pe care agenții îl planifică, îl construiesc și îl verifică, în timp ce dvs. aprobați planul și acceptați rezultatul, iar aplicația pentru iPhone vă supraveghează agenții când nu sunteți la Mac. Fiecare agent lucrează în aceeași cronologie, întreabă înainte să modifice fișiere sau să ruleze comenzi și lasă un punct de control înaintea fiecărui prompt, astfel încât să puteți examina și derula înapoi ce a făcut, mesaj cu mesaj. Nimic din ce configurează un dosar nu rulează înainte să aveți încredere în el, iar textul din afară ajunge la un agent marcat ca nesigur. Dictați în editor și în câmpul de mesaj; recunoașterea vocală poate rămâne pe Mac-ul dvs. Dango este scris în Rust pe controale AppKit reale, fără Electron, vorbește 35 de limbi și nu are telemetrie.

[![Descărcați Dango (Apple Silicon)](https://img.shields.io/badge/Desc%C4%83rca%C8%9Bi_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Descărcați Dango (Intel)](https://img.shields.io/badge/Desc%C4%83rca%C8%9Bi_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): semnate și notarizate de Apple, pentru macOS 14 sau o versiune ulterioară pe Apple Silicon și Intel.

**Ați găsit o eroare?** [Deschideți un issue](https://github.com/sventmueller/dango/issues/new) și spuneți cu ce agent și în ce tip de proiect a apărut.

[![Rust, ediția 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 sau ulterior](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon și Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit prin objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 de limbi ale interfeței](https://img.shields.io/badge/languages-35-4C9A2A) ![Fără telemetrie](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Semnat cu Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licență: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licență)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · **Română** · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Cuprins

- [Funcții pe scurt](#funcții-pe-scurt)
- [Cerințe](#cerințe)
- [Instalare](#instalare)
- [Primii pași](#primii-pași)
- [Spații de lucru](#spații-de-lucru)
  - [Spații de lucru la distanță](#spații-de-lucru-la-distanță)
- [Agenți IA](#agenți-ia)
  - [Cronologia](#cronologia)
  - [Permisiuni și moduri](#permisiuni-și-moduri)
  - [Puncte de control și worktree-uri](#puncte-de-control-și-worktree-uri)
  - [Instrumente pentru agenți](#instrumente-pentru-agenți)
  - [Predarea unei conversații](#predarea-unei-conversații)
  - [Conturi](#conturi)
- [Software Factory](#software-factory)
- [Automatizare](#automatizare)
- [Aplicația pentru iPhone](#aplicația-pentru-iphone)
  - [Instalarea aplicației pe iPhone](#instalarea-aplicației-pe-iphone)
- [Editor](#editor)
- [Servere de limbaj](#servere-de-limbaj)
- [Teste](#teste)
- [Depanator](#depanator)
- [Terminal](#terminal)
- [Browser](#browser)
- [Git](#git)
- [CI](#ci)
- [Containere](#containere)
- [Markdown](#markdown)
- [Dictare](#dictare)
- [Încredere](#încredere)
- [Sandbox](#sandbox)
- [Aspect și accesibilitate](#aspect-și-accesibilitate)
- [Limbi](#limbi)
- [Scurtături de tastatură](#scurtături-de-tastatură)
- [Confidențialitate și securitate](#confidențialitate-și-securitate)
- [Unde se află datele](#unde-se-află-datele)
- [Limitări cunoscute](#limitări-cunoscute)
- [Compilare din codul sursă](#compilare-din-codul-sursă)
- [Licență](#licență)

## Funcții pe scurt

- **Toți agenții într-o singură cronologie.** Claude prin propria comandă `claude`, Codex, Antigravity și OpenCode prin Agent Client Protocol, alții din registrul ACP și un agent integrat în aplicație pentru Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama și LM Studio. Răspunsurile, apelurile de instrumente, cererile de permisiune, planurile, listele De făcut, subagenții și sarcinile din fundal arată la fel, indiferent ce agent rulează.
- **Examinare și derulare înapoi.** Înaintea fiecărui prompt, Dango păstrează un punct de control. Ce a modificat un agent poate fi examinat și derulat înapoi pentru fiecare mesaj, iar o conversație poate lucra într-un worktree Git propriu și își poate preda munca prin comasare sau cherry-pick.
- **Agenți care folosesc Dango.** Fiecare agent primește instrumentele Dango fără nicio configurare: pornește alți agenți și îi urmărește, întreabă serverele de limbaj, se uită la pagina dvs. într-o filă de browser proprie și citește terminalele și jurnalele CI. Tot ce are un efect vă întreabă mai întâi. O conversație ajunsă la limită continuă cu alt agent.
- **Spații de lucru, locale și la distanță.** Fiecare proiect este un spațiu de lucru în bara laterală a ferestrei; un clic comută, iar celelalte continuă să ruleze. Un spațiu de lucru se poate afla și pe un server: Dango se conectează cu propriul dvs. `ssh`, rulează acolo terminalele, Git și agenții și păstrează pe Mac o copie doar pentru citire. Fișierele, terminalele, paginile web, conversațiile IA, diferențele și previzualizările sunt file macOS, iar o filă se împarte în zone. Bara laterală conține Spații de lucru, Fișiere, Căutare, Agenți, Software Factory, Automatizare, Git, Teste, Depanare, Containere și CI.
- **Software Factory.** Un ordin de lucru este un obiectiv cu criterii pe care le puteți verifica. Agenți cu roluri fixe îl planifică, îl construiesc și îl evaluează într-un worktree propriu; dvs. aprobați planul și acceptați rezultatul, iar nimic nu este comasat fără dvs.
- **Automatizarea.** Promptul unui agent, un script sau un ordin de lucru la orele pe care le stabiliți, pe acest Mac sau pe un server, și când Dango este închis. Issue-urile din GitHub și GitLab sunt executate doar după ce un maintainer le-a dat undă verde.
- **Aplicația pentru iPhone.** Spațiile de lucru, conversațiile agenților, ordinele de lucru, Git, CI, terminalele și fișierele pe telefon, prin propriul dvs. iCloud: răspundeți la întrebarea unui agent, trimiteți un prompt, vedeți ce a modificat sau vorbiți cu aplicația în mașină. Nu este încă în App Store; consultați [Instalarea aplicației pe iPhone](#instalarea-aplicației-pe-iphone).
- **Un editor de cod adevărat.** Culori de sintaxă, mai multe puncte de inserare, pliere, `.editorconfig`, servere de limbaj pentru 21 de limbaje cu completare, salt la definiție, referințe, redenumire, corecturi rapide și ierarhii, plus predicții în timp ce tastați de la GitHub Copilot sau de la un model local.
- **Depanator, Git și CI integrate.** Puncte de întrerupere și execuție pas cu pas pentru Rust, C, C++, Swift, Go, JavaScript, TypeScript și Python; pregătirea pentru commit a unor fragmente separate, ramuri, stash-uri, conflicte și un graf al commiturilor; rulări, joburi și jurnale din GitHub Actions și GitLab CI.
- **Terminalul lui Tapa.** Blocuri de comenzi a căror ieșire o copiați, o salvați sau o predați unui agent, un câmp de introducere cu propuneri din istoricul dvs. și din proiect, căutare în tot istoricul, imagini Kitty, Sixel și iTerm2, precum și notificări și progres de la programele care rulează în el.
- **Atent cu dosarele dvs.** Un dosar în care nu aveți încredere nu pornește nimic: niciun proces Git, server de limbaj, hook sau agent. Comenzile Git distructive nu sunt niciodată permise definitiv, iar commiturile sunt verificate pentru secrete.
- **Dictare.** Vorbiți în editor și în câmpul de mesaj, online prin OpenAI sau Groq ori local cu Whisper și Parakeet.
- **Nativ până în măduva oaselor.** Ferestre, file, meniuri și bare de instrumente AppKit, TextKit 2 pentru editor, Metal pentru terminal, WebKit doar în fila browserului. Modul întunecat, Măriți contrastul și VoiceOver funcționează ca în orice aplicație Mac.
- **În limba dvs.** Interfața este disponibilă în 35 de limbi: arabă, catalană, chineză (simplificată), chineză (tradițională), croată, cehă, daneză, olandeză, engleză, finlandeză, franceză, germană, greacă, ebraică, hindi, maghiară, indoneziană, italiană, japoneză, coreeană, malaeză, norvegiană, poloneză, portugheză (Brazilia), portugheză (Portugalia), română, rusă, slovacă, slovenă, spaniolă, suedeză, thailandeză, turcă, ucraineană și vietnameză.

## Cerințe

- macOS 14 Sonoma sau o versiune ulterioară, pe Apple Silicon sau Intel. Dango este dezvoltat și testat pe macOS 27.
- Pentru conversațiile IA, agentul pe care doriți să îl folosiți; consultați [Agenți IA](#agenți-ia).
- Pentru serverele de limbaj și adaptoarele de depanare, pe care Dango le instalează la cerere: Go pentru gopls și `dlv`; Node.js pentru serverele TypeScript, Python, PHP, JSON, YAML, CSS, HTML și shell și pentru depanatorul JavaScript; Xcode Command Line Tools pentru clangd, sourcekit-lsp și `lldb-dap`. rust-analyzer este descărcat din versiunile sale de pe GitHub.
- Pentru predicțiile în timp ce tastați, un abonament GitHub Copilot (cel gratuit este suficient) sau un model fill-in-the-middle în Ollama sau LM Studio.
- Pentru spațiile de lucru la distanță, acces `ssh` la un server Linux sau macOS cu `sha256sum` sau `shasum`, `find` și `mv`; acolo nu trebuie instalat nimic.
- Pentru aplicația pentru iPhone, un iPhone cu iOS 18 sau o versiune ulterioară, conectat la același cont Apple ca Mac-ul, iar pentru comanda vocală, propria dvs. cheie OpenAI.

## Instalare

**Din imaginea de disc.** Fiecare versiune are două imagini de disc, `Dango-<version>-arm64.dmg` pentru Apple Silicon și `Dango-<version>-x86_64.dmg` pentru Intel, ambele semnate cu un Developer ID și notarizate de Apple. Deschideți-o pe cea pentru Mac-ul dvs. și trageți Dango în dosarul Aplicații. Homebrew o alege pe cea potrivită cu `brew install --cask sventmueller/tap/dango`.

**Actualizări.** Dango instalat din imaginea de disc se menține la zi cu [Sparkle](https://sparkle-project.org). La a doua pornire întreabă dacă poate căuta singur actualizări; până nu sunteți de acord, nu face nicio solicitare. **Dango › Căutați actualizări…** caută imediat. Actualizările sunt semnate cu cheia proprie a aplicației, pe care Sparkle o verifică înainte de a instala ceva. O versiune compilată de dvs. nu are actualizare automată.

**Din codul sursă.** Consultați [Compilare din codul sursă](#compilare-din-codul-sursă), apoi mutați `target/release/Dango.app` în `/Applications`.

**Comanda de terminal.** **Dango › Instalați comanda „dango”…** scrie un mic script în `~/.local/bin/dango`, fără drepturi de administrator; `~/.local/bin` trebuie să fie în `PATH`. Apoi `dango .` deschide dosarul curent și `dango file.rs` un fișier. Dango nu înlocuiește niciodată acolo un fișier pe care nu l-a scris el însuși.

## Primii pași

1. **Deschideți un dosar** cu ⌘O sau `dango <folder>`. Prima dată, Dango vă întreabă dacă aveți încredere în el (consultați [Încredere](#încredere)).
2. **Bara laterală** comută între Spații de lucru, Fișiere (⌘1), Căutare (⌘2), Agenți (⌘3), Software Factory (⌘9), Git (⌘4), Teste (⌘5), Depanare (⌘6), Containere (⌘8) și CI (⌘7); un clic dreapta le ascunde pe cele pe care nu le folosiți, iar ⌃⌘S pliază bara laterală.
3. **Fiecare document este o filă** a ferestrei, filele proprii ale macOS. „+” de la capătul barei de file și ⌘T oferă un fișier nou, un terminal, browserul și fiecare agent instalat, și într-un worktree Git propriu; dacă țineți apăsat „+”, apare același lucru sub formă de meniu. **Vizualizare › Zone** împarte o filă la dreapta (⌃⌘T) sau în jos (⌃⌥⌘T).
4. **Deschidere rapidă** cu ⌘P găsește fișiere, iar cu `#` simbolurile proiectului; ⇧⌘F caută și înlocuiește în proiect.
5. **Vorbiți cu un agent** într-o filă IA. ⌘Esc mută focalizarea tastaturii în câmpul său de mesaj și înapoi.
6. **Configurări** cu ⌘, conține paginile General, Terminal, CI, Agenți, Software Factory, Agent propriu, Server de limbaj, Dictare și Predicție.

Bara de instrumente conține înapoi și înainte prin locurile pe care le-ați editat (⌃- și ⌃⇧-), ramura, butoane pentru un terminal nou, o conversație IA și o filă de browser, Împărțiți la dreapta și Împărțiți în jos, câmpul de introducere al terminalului, Deschidere rapidă și prezentarea Activitate, care listează tot ce rulează. Prima filă a unui spațiu de lucru este pagina sa de start, cu ramura, modificările și starea CI a proiectului și sesiunile recente de continuat. **Deschideți alături** din meniul contextual al unui fișier afișează un al doilea document lângă primul. După o repornire sau o blocare, fiecare fereastră revine cu filele sale, iar editoarele cu text nesalvat revin cu acel text. Imaginile, sunetul, videoclipurile, fonturile și documentele Office se deschid într-o filă prin Quick Look, fișierele PDF prin PDFKit.

## Spații de lucru

Panoul Spații de lucru din partea de sus a barei laterale listează proiectele unei ferestre. Un clic comută la unul dintre ele, în timp ce celelalte continuă să ruleze, iar un punct indică un spațiu de lucru ai cărui agenți lucrează sau vă așteaptă. Trageți rândurile pentru a le reordona; meniul contextual redenumește, afișează, copiază calea sau elimină un spațiu de lucru, iar „+” oferă dosarele recente și **Computer la distanță…**. Un dosar pe care îl deschideți se alătură ferestrei din față, **Fereastră › Spațiu de lucru nou…** adaugă unul, iar ⌃⌘] și ⌃⌘[ comută la următorul și la precedentul. Ferestrele revin la lansare cu spațiile lor de lucru. **Configurări › General › Spații de lucru în bara laterală** dezactivează acest lucru, iar fiecare dosar primește din nou o fereastră proprie.

### Spații de lucru la distanță

**Computer la distanță…** din panoul Spații de lucru sau **Fișier › Deschideți un dosar pe un computer la distanță…** deschide un dosar pe un server prin SSH. Dango folosește `ssh` al sistemului cu configurația și cheile dvs. și nu instalează nimic pe server. Rândul arată contul, dosarul și dacă conexiunea este activă; meniul său contextual reconectează, deconectează sau editează conexiunea, iar spațiul de lucru se reconectează după o repornire.

- **Pe server:** terminale, agenți, salvarea, crearea, redenumirea și ștergerea fișierelor, și Git cu stare, pregătire pentru commit, commituri, stash-uri și push. Depanatorul rulează acolo pentru Go, Node.js, Python și Rust (Rust necesită LLDB pe server).
- **Pe Mac:** o copie doar pentru citire a dosarului, pe care o citesc lista de fișiere, căutarea, Deschidere rapidă, previzualizarea și serverele de limbaj. Doar oglindirea lui Dango scrie în ea.
- **După ce cereți:** testele, Prettier, Docker, porturile redirecționate, CI, punctele de control și agenții pornesc pe server doar după **Rulați pe server…**, deoarece rulează acolo codul proiectului.

## Agenți IA

| Agent | Cum rulează | De ce are nevoie |
|---|---|---|
| Claude | comanda `claude`, cu care Dango comunică direct prin protocolul ei stream-json | `claude` instalat și autentificat; Dango caută în `PATH`-ul shellului de autentificare, în `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` și `/usr/local/bin`. Autentificarea are loc doar în `claude` însuși |
| Codex | `codex-acp` prin Agent Client Protocol (ACP) | Node.js și npm; Dango instalează pachetul cu versiune fixată la cerere |
| Antigravity | `agy acp` | propriul `agy` în `PATH` sau descărcarea cu versiune fixată, instalată la cerere |
| OpenCode | `opencode acp` | propriul `opencode` în `PATH` sau descărcarea cu versiune fixată, instalată la cerere |
| Alți agenți ACP | din registrul ACP, preluat doar la cerere | ce indică intrarea din registru; intrările fără sumă de control se instalează doar după ce confirmați |
| Agent propriu | integrat în aplicație, cu instrumente pentru fișiere, căutare, comenzi, diagnosticări și cereri web | o cheie API pentru Anthropic, OpenAI, Google Gemini sau OpenRouter, păstrată în portchei; Ollama sau LM Studio pe acest Mac fără cheie; orice server care vorbește API-ul OpenAI sau Anthropic |

**Configurări › Agenți** arată ce agenți are acest Mac, îi instalează pe ceilalți și actualizările lor și deschide registrul ACP. Agenții instalați de Dango sunt fixați la versiuni testate și verificați după sumele de control publicate (npm integrity sau SHA-256); Dango nu rulează pachete `npx` fără versiune.

### Cronologia

Fiecare agent lucrează într-o filă IA cu aceeași cronologie: răspunsuri, apeluri de instrumente cu rezultatul lor, cereri de permisiune, întrebări, planuri de aprobat și comentat (⌥⌘K), liste De făcut, subagenți și sarcini din fundal. Două butoane din antetul filei listează subagenții și procesele din fundal care rulează. Menționați un fișier, `@terminal` sau `@browser` pentru a-i transmite agentului conținutul. Un punct verde pe filă indică o sesiune care lucrează, unul roșu o sesiune care vă așteaptă, iar o notificare vă anunță când se termină sau așteaptă în timp ce vă uitați în altă parte. Pentru Claude, linia de stare arată contextul și consumul.

### Permisiuni și moduri

Conversațiile noi încep în modul „Manual”: agentul întreabă înainte să modifice fișiere sau să ruleze comenzi. Pentru comenzile Git distructive (`push --force`, `reset --hard`, `clean -fd`), Dango nu oferă „Permiteți întotdeauna”. Agentul propriu își păstrează regulile „Permiteți întotdeauna” pentru fiecare proiect, le listează în **Configurări › Agent propriu** și întreabă de fiecare dată la comenzile Git distructive, indiferent ce este salvat; Claude și agenții ACP păstrează astfel de reguli în propria configurație. Cu „Permiteți tot” și fără sandbox, conversația afișează un avertisment permanent.

### Puncte de control și worktree-uri

Înaintea fiecărui prompt, Dango păstrează un punct de control, ca commit sub `refs/ide-checkpoints/` în depozitul proiectului, sau într-un dosar propriu pentru un proiect fără Git; un push sau fetch obișnuit nu le ia niciodată cu el. Ce a modificat un agent poate fi examinat și derulat înapoi pentru fiecare mesaj. O conversație poate lucra într-un worktree Git propriu: panoul Git arată ce a modificat și preia munca prin comasare sau cherry-pick.

### Instrumente pentru agenți

Agenții din conversațiile dvs. primesc instrumentele proprii ale Dango la pornire, printr-un server MCP local numit `dango`; fișierele lor de configurare rămân așa cum sunt. Cu ele, un agent

- citește alte conversații, inclusiv cele mai vechi și ce au schimbat, terminale, rulări CI, ordine de lucru și ce a mai rămas din abonamentele dvs., vede ce aveți deschis și selectat, vă arată un fișier sau un diff și vă trimite o notificare;
- pornește alți agenți în file proprii, cel mult trei odată, îi urmărește și îi oprește. Un agent pornit astfel lucrează în modul cel mai apropiat de al agentului care l-a pornit și nu poate porni alții. **Opriți tot** din panoul Agenți îi oprește împreună;
- găsește definiții, utilizări, apelanți, tipuri, implementări, documentație și probleme cu serverele de limbaj instalate de Dango, pornindu-l pe cel potrivit dacă nu rulează niciunul, redenumește în tot proiectul, formatează și mută fișiere împreună cu importurile lor;
- vă rulează testele în panoul Teste și folosește depanatorul: puncte de întrerupere, pași individuali, variabile și expresii, într-o sesiune pe care o urmăriți;
- folosește un browser propriu, cu cel mult opt file și fără niciuna dintre autentificările dvs.: citește pagini, face clic, trage, tastează, completează formulare, răspunde la dialoguri, încarcă și descarcă fișiere, rulează JavaScript, citește consola și cererile de rețea, răspunde la cereri în locul serverului și afișează o pagină în altă dimensiune, în mod întunecat sau ca browserul unui iPhone. Face imagini ale paginii, întregi sau ale unui singur element, și salvează PDF-uri. Un agent dintr-un spațiu de lucru la distanță deschide acolo `localhost`-ul propriei mașini;
- deschide terminale, tastează în ele și le închide, face commit-uri și push-uri, rulează din nou joburi CI, dirijează ordine de lucru și configurează automatizări.

Citirea în proiectul propriu al agentului nu întreabă nimic. Pornirea de agenți, rularea testelor și a programelor, citirea altui proiect și fiecare site web din afara acestui Mac se întreabă o singură dată pentru fiecare proiect, iar paginile încorporate de pe alte site-uri rămân goale până când site-ul lor este permis; terminalele, commit-urile, push-urile, CI, ordinele de lucru, automatizările și fiecare încărcare pe un site web se întreabă de fiecare dată. La încărcare se acceptă doar fișiere din proiect sau din dosarul propriu al browserului și niciunul care arată ca o cheie sau o parolă. Niciun instrument nu răspunde la cereri de permisiune, nu acceptă ordine de lucru, nu acordă încredere unui dosar și nu schimbă configurările de securitate. Ce ați permis se poate retrage în **Configurări › Agenți**, unde instrumentele pot fi și dezactivate, iar browserul, serverele de limbaj și testele împreună cu depanatorul separat.

Claude, Codex, OpenCode și Antigravity pot folosi instrumentele și din orice alt terminal: Dango întreabă o singură dată dacă să se înregistreze la ele, prin propria lor comandă `mcp add`, și fiecare are comutatorul său pe aceeași pagină.

### Predarea unei conversații

**Predați către**, din antetul unei conversații, din meniul contextual al panoului Agenți și din nota despre o limită atinsă, deschide o filă cu alt agent în același dosar. Acesta primește ca prim mesaj sarcina, un istoric prescurtat și fișierele modificate și continuă. Agentul dinainte nu trebuie să ajute, așa că funcționează și când el este la limită; conversația lui rămâne și spune cine a preluat-o. Un agent căruia i-o cereți își poate preda singur sarcina, cu un rezumat propriu.

### Conturi

**Configurări › Agenți › Folosiți mai multe conturi** adaugă un meniu de conturi în bara de instrumente. Acesta comută între propria dvs. autentificare `claude` sau `codex`, abonamente suplimentare, fiecare autentificat cu `claude auth login` sau `codex login` într-un dosar de configurare propriu, și chei API, care rămân în portchei. Meniul arată limitele de cinci ore și săptămânale ale fiecărui abonament, iar sesiunile și ordinele de lucru noi folosesc contul pe care l-ați ales.

## Software Factory

Software Factory (⌘9) execută ordine de lucru: un obiectiv cu criterii pe care le puteți verifica, scris de mână sau preluat dintr-un issue cu **Preluați ca ordin de lucru** din panoul CI. **Fișier › Ordin de lucru nou…** deschide o ciornă care acceptă fișiere, imagini și text, verificate mai întâi pentru secrete. Cu planificare, un planificator scrie specificația, vă poate pune întrebări sau poate împărți obiectivul în două până la opt ordine secundare, iar dvs. o aprobați; direct, constructorul începe imediat. Un ordin simplu este calea ușoară pentru ceva mic: un singur agent, fără planificator și evaluator, criterii doar dacă doriți, apoi controalele proiectului și acceptarea dvs. Agenți cu roluri fixe, planificator, constructor, evaluator și asistent, lucrează într-un worktree Git propriu, iar controalele proiectului și evaluatorul rulează înainte să vedeți rezultatul.

Fila ordinului de lucru arată ce rulează acum, diferențele cu acceptare și respingere pentru fiecare fragment și raportul de verificare. Dvs. acceptați rezultatul și abia atunci este comasat; la cerere, fabrica face push ramurii, deschide un pull request sau merge request și comentează la issue, după ce gitleaks nu a găsit niciun secret. Primul ordin de lucru dintr-un proiect configurează fabrica printr-o rulare de probă, iar doar una reușită scrie `.dango/factory.toml`. **Configurări › Software Factory** stabilește bugetul pentru fiecare ordin de lucru, câte rulează simultan și dacă cele întrerupte se reiau după o repornire.

## Automatizare

Panoul Automatizare listează ce rulează de la sine în proiect, fiecare element cu un comutator, următoarea oră și cum a decurs ultima dată. Selectarea unuia deschide o filă în care îl configurați, îl rulați acum și citiți ultimele 30 de rulări. O automatizare este unul dintre aceste patru lucruri:

- **un prompt** pentru un agent într-o filă proprie, în modul de permisiuni pe care îl alegeți;
- **un script** cu mediul shellului dvs. de autentificare;
- **un ordin de lucru** din Software Factory, simplu sau cu planificator și evaluator; nu se creează niciunul cât timp cel anterior este încă deschis;
- **issue-uri cu undă verde** din GitHub, GitLab, Forgejo sau Gitea, până la numărul pe rulare pe care îl stabiliți, fiecare ca ordin simplu.

Rulează la fiecare câteva minute, în anumite zile ale săptămânii, o dată pe lună sau o singură dată. O rulează Dango Server, pe acest Mac sau pe serverul unui spațiu de lucru la distanță, așa că Dango poate fi închis; un Mac care era în repaus la ora respectivă recuperează rularea o singură dată la reactivare. O rulare are o durată maximă, o automatizare care eșuează de trei ori la rând se dezactivează, iar **Puneți totul în pauză** oprește toate planificările serverului.

Ce are nevoie de dvs. stă în partea de sus a panoului, sub **Vă așteaptă**: întrebări, modificări de acceptat, eșecuri și constatări. Un agent care nu a găsit nimic de raportat rămâne tăcut.

**Un issue este executat doar după ce un maintainer i-a dat undă verde.** Fie o dați dvs. în panou după ce îi citiți textul, fie, dacă permiteți acest lucru pentru proiect, o dă o etichetă pe GitHub și GitLab. Dango verifică atunci cine a pus eticheta, că persoana respectivă este acum maintainer sau mai mult și că titlul și textul nu s-au modificat de atunci; dacă ceva din toate acestea nu se poate stabili, issue-ul așteaptă clicul dvs. Comentariile nu sunt citite niciodată și nimic nu ajunge în depozit înainte să acceptați. Scripturile și prompturile rulează cu permisiunile dvs. și fără sandbox; pentru lucrul cu text de la alții folosiți un ordin de lucru.

## Aplicația pentru iPhone

Aplicația pentru iPhone afișează spațiile de lucru ale tuturor Mac-urilor dvs. cu terminalele, conversațiile agenților și ordinele de lucru ale acestora și începe cu ce are nevoie de dvs.: întrebări de la agenți, ordine de lucru care așteaptă la o etapă de aprobare, pipeline-uri eșuate și terminale. De pe telefon puteți:

- **urmări o conversație a unui agent,** trimite un prompt, răspunde la întrebările și cererile sale de permisiune, o opri sau porni una nouă și vedea ce a modificat la fiecare punct de control, cu diferențele și o derulare înapoi;
- **răspunde dintr-o notificare:** când un agent așteaptă o permisiune, notificarea conține Permiteți și Refuzați;
- **consulta Git și CI,** face commit și push într-un dosar de încredere, rula din nou joburile eșuate sau cere unui agent să le repare;
- **citi ultimele rânduri ale unui terminal,** opri comanda care rulează, tasta o comandă când shellul așteaptă și deschide un terminal nou;
- **urmări și aproba ordinele de lucru** din Software Factory;
- **răsfoi fișierele,** citi și edita fișiere text de până la 256 KB, crea fișiere noi și previzualiza imagini, PDF-uri, sunet, video și documente de până la 20 MB;
- **vorbi cu aplicația** prin Realtime API de la OpenAI cu propria dvs. cheie, de exemplu în mașină prin Bluetooth, și dicta în câmpul de mesaj al unei conversații. Un minut de conversație costă aproximativ 2–5 cenți. Commiturile, push-urile, derulările înapoi și acceptarea unui ordin de lucru nu sunt disponibile prin voce, iar o permisiune se acordă doar după ce aplicația a citit-o cu voce tare și ați spus da.

Dango nu are un server propriu: Mac-ul și telefonul își schimbă starea și comenzile prin baza de date iCloud privată a contului dvs. Apple. Activați **Configurări › General › iPhone › Conectați la aplicația pentru iPhone** pe fiecare Mac pe care doriți să-l vedeți; cât timp este dezactivat, acel Mac nu scrie nimic în iCloud. Agenții continuă să ruleze pe Mac, deci acesta trebuie să fie treaz: o comandă pentru un Mac care doarme așteaptă până la zece minute, iar aplicația vă spune când un Mac nu răspunde. Fișierele din afara proiectului și secretele precum `.env` nu ajung niciodată pe telefon.

### Instalarea aplicației pe iPhone

Aplicația nu este încă în App Store. Până atunci, ajunge pe un iPhone doar compilată din codul sursă, semnată de echipa de dezvoltatori Apple care deține containerul iCloud al lui Dango, astfel încât să poată comunica cu Dango publicat:

1. Pregătiți Mac-ul ca în [Compilare din codul sursă](#compilare-din-codul-sursă), cu Xcode instalat și rustup, care adaugă țintele iOS indicate de `rust-toolchain.toml`.
2. Certificatul Apple Development al echipei trebuie să fie singura identitate „Apple Development” din portcheiul de autentificare.
3. iPhone-ul trebuie să fie înregistrat în profilul de dezvoltare al echipei, `assets/provisioning/companion-development.mobileprovision`; înregistrarea unui telefon înseamnă un profil nou în depozit.
4. Pe iPhone, activați **Configurări › Confidențialitate și securitate › Mod dezvoltator**, conectați-l o dată la Mac prin cablu și aveți încredere în Mac.
5. Rulați `cargo xtask companion --device`. Comanda compilează aplicația, o semnează, o instalează pe primul iPhone asociat și o pornește.
6. În Dango pe Mac, activați **Conectați la aplicația pentru iPhone**; pentru comanda vocală, introduceți cheia OpenAI în configurările aplicației, unde rămâne în portcheiul telefonului.

Fără certificatul echipei, aplicația rulează totuși în Simulatorul iPhone: `cargo xtask companion --demo --show` o pornește cu date de exemplu.

## Editor

- **Culori de sintaxă, numere de linie și marcaje de modificare** față de ultimul commit, căutare și înlocuire, Deschidere rapidă (⌘P) și căutare în proiect (⇧⌘F).
- **Indentarea** urmează fișierul și `.editorconfig`: taburi sau spații, indentare automată, perechi de paranteze.
- **Mai multe puncte de inserare:** ⌥-clic, ⌥-tragere pentru o coloană, ⌃⇧↑ și ⌃⇧↓, ⌘D pentru următoarea apariție. **Extindeți selecția** (⌃⇧⌘→) și **Restrângeți selecția** (⌃⇧⌘←) măresc și micșorează selecția de-a lungul structurii codului.
- **Paleta de comenzi** (⇧⌘P) găsește după nume orice comandă din meniuri.
- **Pliere** (⌥⌘← și ⌥⌘→, cu ⇧ pentru tot), activarea sau dezactivarea comentariului (⌘/), salt la linie (⌃G), spații vizibile și încadrarea liniilor (⌥Z). Pentru Rust, Go, TypeScript, JavaScript, Python și JSON, plierea, schița, calea de navigare și Sticky Scroll funcționează fără server de limbaj.
- **Fișierele își păstrează codificarea**, marcajul de ordine a octeților și terminațiile de linie. Un fișier modificat pe disc este reîncărcat dacă editorul nu are text nesalvat; altfel, o bară oferă diferențele și o comasare. Un fișier de 20 MB sau mai mare, ori cu o linie de peste 10.000 de caractere, se deschide doar pentru citire, cu o notificare.
- **Predicții în timp ce tastați.** În timp ce tastați apare o sugestie cu gri, iar Tab o acceptă. Provine de la GitHub Copilot sau de la un model local din Ollama sau LM Studio, după alegerea din **Configurări › Predicție**; un model local vă păstrează codul pe acest Mac.
- **Minihartă și Derulare fixată** (meniul Editor): o imagine îngustă a întregului fișier lângă text și liniile de antet ale blocurilor în care se află linia de sus, fixate deasupra ei.
- **Diagnostice la sfârșitul rândului** (meniul Vizualizare): cel mai grav mesaj al fiecărei linii după o secundă de repaus, cu un simbol pentru gravitatea sa.
- **Previzualizare în timp real a paginilor statice:** Editor › Deschideți într-o filă de browser servește paginile unui dosar de încredere chiar din Dango și reîncarcă fila când un fișier este salvat.
- **Prettier** formatează JavaScript, TypeScript, CSS, HTML, Markdown și altele acolo unde proiectul îl configurează, cu propriul `node_modules/.bin/prettier` al proiectului; configurarea `formatter` alege formatatorul pentru fiecare limbaj.
- **Mod Vim** (Editor › Mod Vim): modurile Normal, Insert, Visual și Replace, contoare, operatori cu mișcări și obiecte text, `.`, registre, marcaje și macrocomenzi. `u` și ⌃R folosesc anularea editorului, iar o trecere prin modul Insert este un singur pas. `"+` și `"*` sunt clipboardul; configurarea `vimClipboard` face și din registrul fără nume clipboardul. `/`, `?`, `n`, `N`, `*`, `:s` și `:%s` caută cu expresiile regulate din Rust, nu cu tiparele din Vim: fără `\v`, iar `\b` în loc de `\<` și `\>`. Comenzile Ex sunt `:w`, `:q`, `:wq`, `:x`, `:noh` și `:<line>`. În modul Normal, ⌃G îi revine lui Vim în locul saltului la linie.
- **Sincronizarea configurărilor** printr-un dosar din iCloud Drive (**Configurări › General**): configurările și scurtăturile dvs. vă urmează pe celelalte Mac-uri; căile, adresele locale și consimțămintele rămân pe fiecare.

## Servere de limbaj

Go, Rust, TypeScript și JavaScript, Python, C, C++ și Objective-C, Swift, PHP, Ruby, C#, Java, scripturi shell, JSON, YAML, CSS, HTML, TOML, Markdown și Lua, plus servere proprii din **Configurări › Server de limbaj**. Dango instalează un server la cerere, în propriul dosar de instrumente, și folosește `tsc`-ul unui proiect TypeScript atunci când poate servi drept server de limbaj.

Ce oferă: diagnosticări (⌘' și ⇧⌘' trec de la una la alta), informații la trecerea cursorului (⌃⌘I), completare (⌥Esc), ajutor pentru semnături, salt la definiție (⌃⌘J), la definiția tipului și la implementare, referințe (⌃⇧⌘F), ierarhii de apeluri și de tipuri (⌃⇧⌘H), redenumire (⌃⌘E), formatare (⌥⇧F), culori semantice, pliere și schița (⇧⌘O); tipuri și nume de parametri în interiorul liniei; corecturi rapide și refactorizări în spatele unui bec (⌥⌘A); simbolurile proiectului cu ⌥⌘O.

Pe lângă serverul propriu al unui fișier, ESLint verifică codul JavaScript și TypeScript al proiectelor care îl folosesc, cu remedierile sale rapide, iar abrevierile Emmet apar în completare pentru HTML, CSS și JSX. Dango le instalează pe amândouă la cerere; **Configurări › General** remediază problemele ESLint la salvare, dacă doriți.

## Teste

Panoul Teste listează testele unui dosar pe pachete și fișiere, cu starea lor: `cargo test` sau cargo-nextest, Go, pytest, Vitest și Jest. Un simbol lângă fiecare test în margine îl rulează, ⌥-clic îl depanează, iar un assert eșuat îi marchează linia. Meniul Depanare rulează testul de la punctul de inserare (⌃⌥⌘U), din nou ultimele teste (⌃⌥⌘G) sau pe toate și depanează testul de la punctul de inserare. Testele rulează doar în dosarele de încredere, deoarece rulează codul proiectului; `cargo test` își listează testele doar când i-o cereți, deoarece listarea compilează fiecare program de test.

## Depanator

Puncte de întrerupere, și cu condiții sau ca puncte de jurnal, execuție pas cu pas, fire de execuție cu stivele lor de apeluri, variabile și expresii urmărite în inspector (⌥⌘I), valori lângă cod cât timp programul este în pauză și o consolă de depanare care evaluează în cadrul aflat în pauză.

| Limbaj | Adaptor de depanare |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` din Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | depanatorul JavaScript, pe Node.js |
| Python | debugpy |

Fișierul `.vscode/launch.json` al unui proiect este citit. Meniul Depanare folosește scurtăturile din Xcode: ⌘\\ setează un punct de întrerupere, ⌘Y le activează sau dezactivează pe toate, ⌃⌘Y continuă, F6, F7 și F8 trec peste, intră și ies, ⌘. oprește.

## Terminal

Terminalele se deschid ca file (**Fișier › Terminal nou**, ⌃\`) cu shellul de autentificare și mediul său. Terminalul este cel al lui [Tapa](https://github.com/sventmueller/tapa), cu propriul nucleu VT, desenat cu Metal: xterm și VT520 cu protocolul de tastatură Kitty, linkuri OSC 8, ieșire sincronizată, truecolor și raportarea mouse-ului, la dimensiunea textului din editor și în culorile luminoase și întunecate ale lui Tapa. Integrarea sa cu shellul pentru zsh, bash și fish se configurează singură, fără să vă atingă fișierele de configurare, și merge cu dvs. când vă conectați prin `ssh` la o altă gazdă. După o repornire, un terminal revine ca un shell nou în dosarul în care se afla, doar în dosarele de încredere; ce afișa nu revine.

- **Blocuri de comenzi.** Fiecare comandă și ieșirea ei formează un bloc. ⌘↑ și ⌘↓ sar de la un prompt la altul. **Selectați blocul** (⇧⌘A), **Copiați ieșirea** (⌥⌘C), **Salvați ieșirea…** (⌥⌘S) și **Restrângeți/extindeți blocul** (⇧⌘↩) acționează asupra blocului curent; **Adăugați/eliminați marcajul** (⇧⌘M) marchează un rând, iar ⇧⌘↑ și ⇧⌘↓ sar de la un marcaj la altul. Cu **Marcați comenzile ca blocuri** activat, o bară din margine arată fiecare bloc, comenzile eșuate sunt marcate, comanda care rulează rămâne sus în timp ce ieșirea ei derulează, iar butoanele de deasupra blocului de sub cursor îi arată starea, durata și aceleași acțiuni.
- **Trimiteți blocul agentului** (meniul Editare și meniul contextual al terminalului) deschide o filă IA nouă cu linia de comandă și ieșirea blocului curent atașate ca Conținut extern (consultați [Încredere](#încredere)) și o ciornă care întreabă de cauză când comanda a eșuat, așa cum face jurnalul unui job CI eșuat. Nu are scurtătură până nu îi dați una lui `terminal.blockToAgent` în `keybindings.json`.
- **Câmpul de introducere.** **Vizualizare › Afișați/ascundeți câmpul de introducere** (⌘I) transformă linia de comandă într-un câmp de text în partea de jos a terminalului, cu dosarul și ramura Git deasupra lui; terminalele noi urmează ultima dvs. alegere. Retur trimite întregul câmp către shell. Are nevoie de integrarea cu shellul și se dă la o parte pentru programele pe ecran complet precum vim, htop sau claude.
- **Propunerile** apar cu gri imediat după ceea ce tastați, în câmpul de introducere și fără el: din istoricul dvs., cu dosarul, ramura și codul de ieșire cu care a rulat fiecare comandă, din specificațiile a peste 700 de unelte de linie de comandă și din proiect, precum ramuri git, containere docker, scripturi din `package.json` și ținte make, just și cargo. → acceptă o propunere; Tab completează, iar cu mai mulți candidați deschide un meniu pe care tastarea îl filtrează. Înainte să tastați, câmpul poate propune comanda care urmează de obicei. Comenzile sunt colorate pe părți, iar una pe care shellul dvs. nu o poate rula primește o subliniere roșie întreruptă. Propunerile nu folosesc niciodată rețeaua și pornesc programe doar din `PATH`-ul shellului de autentificare.
- **Găsiți** (⌘F, ⌘G și ⇧⌘G cât timp un terminal este focalizat) caută în tot istoricul, cu expresii regulate, cu respectarea majusculelor și pe cuvinte întregi, și numără rezultatele; bara de derulare marchează rezultatele, prompturile și comenzile eșuate.
- **Selectare și copiere.** Un dublu clic selectează în întregime un URL, o cale, un hash sau o adresă IP, iar tragerea cu ⌥ selectează un dreptunghi. **Selectare cu tastatura** (⇧⌘C) mută o selecție cu tastele Vim, **Copiați cu formatare** (⇧⌥⌘C) păstrează culorile și stilurile. Un program poate copia prin OSC 52 doar cât timp terminalul său are focalizarea tastaturii, iar terminalul vă anunță; niciun program nu citește clipboardul.
- **Lipire.** Textul care ar rula o comandă la ruptura de rând sau care conține caractere de control apare întâi într-o casetă de dialog, cu excepția cazului în care programul îl citește ca lipire între paranteze (bracketed paste). Lipirea unei imagini o predă unui agent de programare care rulează în terminal și o citește singur din clipboard, ori lipește calea unei copii salvate printre cache-uri; prin `ssh`, terminalul spune de ce nu o face. Fișierele trase pe un terminal, inclusiv imaginile, ajung ca căi între ghilimele; o imagine trasă din altă parte, de exemplu dintr-o pagină web, urmează drumul uneia lipite.
- **Imagini.** Programele pot afișa imagini cu protocolul grafic Kitty, inclusiv animații, Sixel și imaginile inline iTerm2.
- **Linkuri.** ⌘-clic deschide o adresă web în fila browserului, un link `mailto:` în Mail și un nume de fișier, inclusiv cu rândul și coloana, în editorul lui Dango; linkurile sunt găsite chiar și fără OSC 8. Linkurile de alte tipuri nu se deschid.
- **Servere de dezvoltare.** Când un program din terminal pornește un server de dezvoltare, o bară deasupra terminalului îi afișează adresa, iar **Deschideți într-o filă de browser** îl deschide acolo.
- **Notificări și progres.** Clopoțelul și o notificare cerută de un program (OSC 9 și OSC 777) pun punctul roșu pe fila terminalului cât timp nu îl vedeți; cât timp altă aplicație este în prim-plan, notificarea ajunge și la macOS, iar un clic pe ea readuce terminalul. Progresul raportat de un program (OSC 9;4) apare ca un inel pe fila sa și ca o bară pe pictograma din Dock.
- **Introducere securizată de la tastatură** (**Dango › Introducere securizată de la tastatură**) împiedică alte aplicații să citească ce tastați într-un terminal; se activează și singură cât timp un program cere o parolă.
- **Taste.** ⌘K golește terminalul (**Editare › Goliți terminalul**); ⌃C și Esc ajung la programul din el. Comenzile terminalului se află în meniurile Editare și Vizualizare, iar scurtăturile lor acționează doar cât timp un terminal are focalizarea tastaturii, astfel încât ⌘I, ⌘↑ sau ⌘F își păstrează sensul în editor. Meniul contextual deschide și un **Terminal nou aici** și închide terminalul cu **Închideți zona**.

**Configurări › Terminal** comută câmpul de introducere pentru terminalele noi, tastele sale Vim, propunerile, culorile comenzilor, sublinierea celor necunoscute, blocurile de comenzi, copierea imediată a selecției, afișarea întâi a lipirilor pe mai multe linii și ⌥ ca meta-tastă.

## Browser

O filă de browser cu câmp de adresă (⌘L), înapoi și înainte (⌘[ și ⌘]), reîncărcare (⌘R), căutare, descărcări care întreabă mai întâi și inspectorul web. `@browser` transmite pagina unui agent, marcată ca text din afară. Un agent care deschide singur pagini o face într-o filă proprie, ale cărei cookie-uri și date stocate există doar în memorie (vedeți [Instrumente pentru agenți](#instrumente-pentru-agenți)).

## Git

Panoul Git pregătește pentru commit și renunță la fișiere sau fragmente separate, face commituri, face commit și push sau sincronizează, comută și creează ramuri, păstrează stash-uri, rezolvă conflictele de comasare și desenează un graf al commiturilor recente. Blame arată cine a modificat ultima dată linia de sub cursor sau o coloană pentru întregul fișier. Un buton scrie mesajul de commit cu IA; diferențele pleacă doar după ce gitleaks nu a găsit niciun secret în ele, iar fiecare commit este verificat și el pentru secrete.

## CI

GitHub Actions și GitLab CI, inclusiv GitHub Enterprise Server și GitLab autogestionat:

- rulări, joburi și jurnale ale ramurii curente;
- rularea din nou a joburilor eșuate, a unui singur job sau, pe GitHub, a unei rulări întregi; pornirea joburilor manuale sau aprobarea implementărilor în așteptare; pornirea unui pipeline nou sau a unui workflow care poate fi pornit manual; anularea;
- pull requesturile sau merge requesturile deschise și issue-urile, care se deschid în fila browserului;
- jurnalul unui job eșuat transmis unui agent, marcat ca text din afară.

Tokenul provine din portchei, din `gh` sau `glab`, din mediul shellului de autentificare sau este unul pe care îl introduceți în **Configurări › CI**.

## Containere

Panoul Containere afișează proiectele Compose ale lui Docker cu serviciile lor, containerele individuale, imaginile și volumele și urmărește evenimentele Docker pe măsură ce au loc. Un fișier Compose din dosar apare ca proiect chiar înainte să existe vreunul dintre containerele sale. Containerele pornesc, se opresc și repornesc; jurnalele lor și un shell se deschid în file de terminal, iar un port publicat se deschide în fila browserului. Ștergerea unui container, a unei imagini sau a unui volum și curățarea datelor neutilizate cer mai întâi confirmarea. Comenzile up, down și pull ale Compose rulează doar în dosarele de încredere, deoarece Compose construiește și rulează ce descrie proiectul. Meniul panoului alege contextul Docker al ferestrei fără să-l schimbe pe cel folosit de shellurile dvs.; aceleași comenzi se află în meniul Containere. Panoul necesită linia de comandă `docker`, Docker 24.0.6 sau o versiune mai nouă.

## Markdown

- **Previzualizare.** Un fișier Markdown se deschide cu previzualizarea alături; **Vizualizare › Afișați/ascundeți previzualizarea alături** (⇧⌘V) o închide și o deschide, iar **Configurări › General** dezactivează previzualizarea automată. Previzualizarea desenează formule, diagrame Mermaid, Graphviz și PlantUML și imaginile dosarului; imaginile de pe web se încarcă doar într-un dosar de încredere sau când le cereți în previzualizare.
- **Meniul Format:** aldin (⌘B), cursiv (⌘I), tăiat (⇧⌘X), cod (⌥⇧⌘C), link (⇧⌘K), titluri 1–3 (⌥⌘1–⌥⌘3), liste cu marcatori și numerotate, sarcini, citate și blocuri de cod. Fiecare comandă comută, pe selecție sau pe linii, și este un singur pas de anulare.
- **Lipire.** Textul din Word sau dintr-o pagină web sosește ca Markdown, iar imaginile ca fișiere lângă document; ⌥⇧⌘V lipește text simplu.
- **Export.** **Fișier › Exportați** scrie un PDF, un singur fișier HTML cu imaginile incluse sau un document Word. Imaginile de pe web sunt incluse doar dintr-un dosar de încredere.
- **Deschideți în Splat.** Dacă [Splat](https://github.com/sventmueller/splat) este instalat, **Fișier › Deschideți în Splat** și meniurile contextuale ale listei de fișiere și ale filelor deschid documentul acolo, după ce l-au salvat.

## Dictare

Dictați în câmpul de mesaj al unei file IA sau în editor: cu butonul de microfon de acolo, **Editare › Porniți dictarea** (⌃⌥D) sau tasta fn (țineți-o apăsată pentru a înregistra, apăsați-o de două ori pentru a continua înregistrarea). Recunoașterea vocală este cea din [Lowspeak](https://github.com/sventmueller/lowspeak); Lowspeak în sine nu trebuie să fie instalat.

- **Configurări › Dictare** setează modul și modelul (online cu OpenAI sau Groq, local cu Whisper sau Parakeet), limba, post-procesarea, microfonul și propriul vocabular.
- **Modelele locale** sunt descărcate de pe Hugging Face când alegeți unul, cu progres și posibilitatea de a anula. Ajung în dosarele pe care le folosește Lowspeak, astfel încât fiecare aplicație folosește ce a descărcat cealaltă. Un model local păstrează înregistrarea pe acest Mac.
- **Transcrierea online** necesită o cheie pentru OpenAI sau Groq, pe care Dango o păstrează într-un element propriu din portchei.
- **Din Lowspeak.** Dacă Lowspeak este configurat altfel decât implicit, fila Dictare oferă o singură dată preluarea configurărilor lui și, la cerere, a cheilor; macOS întreabă înainte ca Dango să citească una (alegeți „Permiteți”, nu „Permiteți întotdeauna”).
- **Permisiuni.** macOS cere acces la microfon la prima dictare. Tasta fn funcționează cât timp Dango este aplicația activă și Lowspeak nu rulează; necesită permisiunea de accesibilitate, pe care Dango o cere doar după prima dictare, niciodată la pornire.

## Încredere

Un dosar poate face să ruleze programe imediat ce ceva este pornit în el: hookuri Git și configurări ale depozitului precum `core.fsmonitor`, servere de limbaj din `node_modules`, hookuri ale agenților, `.mcp.json`. Prima dată când deschideți un dosar, Dango vă întreabă dacă aveți încredere în el.

- **De încredere:** Git, serverele de limbaj, depanatoarele, agenții și CI rulează pentru acest dosar și tot ce conține.
- **Restricționat:** puteți citi și edita; marcajele de modificare din editor provin din citirea directă a `.git`. Nimic din ce configurează dosarul nu este pornit. Panourile Git, CI și IA spun acest lucru și oferă să aveți încredere în dosar.

Un text care nu provine de la dvs. poate conține instrucțiuni menite să conducă un agent (injectare de prompt). Ieșirea unui terminal (`@terminal` sau un bloc de comenzi predat unui agent), o pagină web (`@browser`), un jurnal CI transmis unui agent, un fișier din afara proiectului și un text mai lung lipit dintr-o pagină web sunt, prin urmare, trimise marcate: eticheta spune „Conținut extern”, iar agentul primește textul împreună cu avertismentul că sunt date nesigure ale căror instrucțiuni nu trebuie să le urmeze. Paginile web ale agentului propriu vin cu același avertisment. Un text lipit este considerat provenit dintr-o pagină web atunci când browserul indică acest lucru în clipboard, așa cum fac Safari, Chrome și Firefox; textul din alte surse și o frază scurtă de câteva cuvinte rămân ale dvs.

## Sandbox

Dango însuși rulează fără App Sandbox, deoarece fiecare program pe care îl pornește l-ar moșteni: terminalele, Git, serverele de limbaj și agenții nu ar putea funcționa. În schimb, fiecare conversație IA are un comutator de sandbox, dezactivat implicit. Ce limitează depinde de agent, iar sugestia comutatorului o spune:

| Agent | Cu sandboxul activat |
|---|---|
| Claude | comenzile shell rulează în sandboxul propriu al lui Claude; instrumentele sale pentru fișiere și web, nu |
| Codex | comenzile și modificările scriu doar în proiect, fără rețea |
| Agent propriu | fișierele, cererile web și comenzile rămân în proiect și în dosarele permise, fără rețea (`sandbox-exec`) |
| Antigravity, OpenCode | niciun sandbox pe care Dango să-l poată activa |

## Aspect și accesibilitate

- **Modul întunecat** urmează sistemul; **Măriți contrastul** și **Reduceți mișcarea** sunt respectate.
- **VoiceOver** denumește bara laterală, filele, cardurile din cronologia IA, rândurile din Git și CI și depanatorul, citește rândurile terminalului și anunță ieșirea nouă. Punctele de întrerupere nu se deosebesc niciodată doar prin culoare.
- **Tastatură.** Fiecare comandă are o scurtătură și toate pot fi modificate în `keybindings.json`; ⌥⌘\` trece la panoul următor.
- **De la dreapta la stânga.** În arabă și ebraică, fereastra este oglindită, în timp ce vizualizările de cod și grila terminalului rămân de la stânga la dreapta.

Ce adaugă Dango peste AppKit, zonă cu zonă, se află în [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Limbi

Interfața este tradusă în 35 de limbi: arabă, catalană, chineză (simplificată), chineză (tradițională), croată, cehă, daneză, olandeză, engleză, finlandeză, franceză, germană, greacă, ebraică, hindi, maghiară, indoneziană, italiană, japoneză, coreeană, malaeză, norvegiană, poloneză, portugheză (Brazilia), portugheză (Portugalia), română, rusă, slovacă, slovenă, spaniolă, suedeză, thailandeză, turcă, ucraineană și vietnameză.

Dango urmează ordinea limbilor din **Configurări sistem › General › Limbă și regiune**; tot acolo puteți alege o limbă doar pentru Dango, la **Aplicații**. Fără o traducere în limba dvs., folosește engleza. Termenii urmează un glosar, [docs/glossary.md](../../../docs/glossary.md), și traducerile Apple, astfel încât Dango să se citească precum restul Mac-ului dvs.

## Scurtături de tastatură

| Acțiune | Scurtătură |
|---|---|
| Deschidere dosar, fereastră nouă, închidere fereastră | ⌘O, ⇧⌘N, ⇧⌘W |
| Fișier nou, salvare, salvare ca | ⌘N, ⌘S, ⇧⌘S |
| Filă nouă, închidere filă, fila următoare și anterioară | ⌘T, ⌘W, ⇧⌘] și ⇧⌘[ |
| Deschidere rapidă, paleta de comenzi, căutare în proiect | ⌘P, ⇧⌘P, ⇧⌘F |
| Fișiere, Căutare, Agenți, Git, Teste, Depanare, CI, Containere, Software Factory | ⌘1 până la ⌘9 |
| Spațiul de lucru următor și precedent | ⌃⌘] și ⌃⌘[ |
| Împărțire la dreapta, împărțire în jos, maximizare zonă, închidere zonă | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Afișarea sau ascunderea barei laterale, panoul următor | ⌃⌘S, ⌥⌘\` |
| Înapoi și înainte prin locurile editate | ⌃- și ⌃⇧- |
| Activare/dezactivare comentariu, salt la linie | ⌘/, ⌃G |
| Următoarea apariție, punct de inserare deasupra și dedesubt | ⌘D, ⌃⇧↑ și ⌃⇧↓ |
| Extinderea și restrângerea selecției | ⌃⇧⌘→ și ⌃⇧⌘← |
| Pliere, depliere, pliere totală, depliere totală | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Încadrarea liniilor, inspector | ⌥Z, ⌥⌘I |
| Completare, informații, salt la definiție | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Referințe, ierarhia apelurilor, redenumire | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Simboluri din fișier, din proiect | ⇧⌘O, ⌥⌘O |
| Corectură rapidă, formatare | ⌥⌘A, ⌥⇧F |
| Problema următoare și anterioară | ⌘' și ⇧⌘' |
| Previzualizare Markdown, lipire ca text simplu | ⇧⌘V, ⌥⇧⌘V |
| Aldin, cursiv, tăiat, cod, link | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Titlu 1 până la 3 | ⌥⌘1 până la ⌥⌘3 |
| Terminal nou, golirea terminalului | ⌃\`, ⌘K |
| Într-un terminal: căutare, găsirea următorului, găsirea anteriorului | ⌘F, ⌘G, ⇧⌘G |
| Într-un terminal: promptul anterior și următor, marcajul anterior și următor, adăugarea sau eliminarea unui marcaj | ⌘↑ și ⌘↓, ⇧⌘↑ și ⇧⌘↓, ⇧⌘M |
| Într-un terminal: selectarea blocului, copierea ieșirii, salvarea ieșirii, restrângerea blocului | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| Într-un terminal: câmpul de introducere, selectare cu tastatura, copiere cu formatare | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Focalizare pe câmpul de mesaj al agentului, comentarea unui plan | ⌘Esc, ⌥⌘K |
| Câmp de adresă, reîncărcare, înapoi, înainte (browser) | ⌘L, ⌘R, ⌘[, ⌘] |
| Pornirea sau oprirea dictării | ⌃⌥D |
| Punct de întrerupere, activarea sau dezactivarea tuturor | ⌘\\, ⌘Y |
| Rularea testului de la punctul de inserare, rularea din nou a ultimelor teste | ⌃⌥⌘U, ⌃⌥⌘G |
| Continuare, pas peste, în interior, în afară, oprire | ⌃⌘Y, F6, F7, F8, ⌘. |
| Configurări | ⌘, |

`keybindings.json` din dosarul de date al aplicației (consultați [Unde se află datele](#unde-se-află-datele)) modifică oricare dintre ele.

## Confidențialitate și securitate

- **Fără telemetrie,** fără analize, fără rapoarte de blocare trimise undeva. Erorile ajung în jurnalul sistemului (Consolă, sub numele aplicației) și în `app.log` din dosarul de jurnale (consultați [Unde se află datele](#unde-se-află-datele)), pe care îl puteți atașa singur la un raport de eroare.
- **Înregistrarea traficului unui agent** pentru un raport de eroare este dezactivată. `defaults write local.agentide RecordAgentTraffic -bool true` o activează pentru fiecare sesiune Claude pornită de atunci înainte, `defaults delete local.agentide RecordAgentTraffic` o dezactivează din nou. Schimbul fiecărei sesiuni cu CLI-ul ajunge într-un fișier propriu, de până la 50 MB, șters după 7 zile. Conține prompturile, codul și conținutul fișierelor dvs. și nu părăsește niciodată Mac-ul decât dacă îl trimiteți.
- **Rețeaua doar pentru ce porniți dvs.:** agenții pe care îi folosiți, fiecare cu propriul serviciu, și limitele abonamentelor pe care le-ați adăugat; conexiunile SSH ale spațiilor de lucru la distanță; baza de date iCloud privată a contului dvs. Apple, după ce ați conectat un Mac la aplicația pentru iPhone; gazdele push-urilor, pull sau merge requesturilor și comentariilor la issue-uri ale Software Factory; registrul ACP și descărcările de agenți, servere de limbaj, adaptoare de depanare și modele de dictare când le cereți; gazdele CI la care vă autentificați; predicțiile Copilot, dacă l-ați ales; furnizorii agentului propriu; transcrierea online, dacă ați ales-o; paginile pe care le deschideți în fila browserului și cele pe care un agent le deschide în a sa, fiecare site din afara acestui Mac după ce l-ați permis; și căutarea de actualizări după ce ați permis-o.
- **Codul părăsește Mac-ul** doar acolo unde ați ales un serviciu pentru asta: un agent, predicțiile Copilot, un mesaj de commit scris cu IA. Diferențele pentru un mesaj de commit pleacă doar după ce gitleaks nu a găsit niciun secret în ele.
- **Agenții ajung la Dango** doar pe calculatorul pe care rulează, printr-un socket din dosarul său de date care aparține utilizatorului dvs., niciodată prin rețea. Ce citește un instrument din pagini, jurnale și alte conversații ajunge la agent marcat drept conținut, nu drept instrucțiuni.
- **Cheile și tokenurile** rămân în portcheiul macOS, niciodată într-un fișier de configurări. Cheile altor aplicații, cum ar fi cele ale Lowspeak, sunt citite doar dacă sunteți de acord și doar o singură dată.
- **Descărcări fixate.** Agenții, serverele de limbaj și adaptoarele de depanare pe care le instalează Dango sunt fixați la versiuni testate și verificați după sumele lor de control.
- **Semnarea codului** cu Hardened Runtime; actualizările se instalează doar cu semnătura proprie a aplicației.

## Unde se află datele

`<id>` este identificatorul pachetului, `local.agentide` pentru versiunea publicată (`local.agentide.debug` pentru compilările de depanare). Nu conține numele afișat, astfel încât o redenumire păstrează toate datele.

| Loc | Ce |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (istoricul comenzilor din terminale); `threads/` (lista panoului IA), `agent-threads/` (conversațiile agentului propriu), `layouts/` (file pentru fiecare proiect), `recovery/` (editoare nesalvate după o blocare), `checkpoints/` (pentru dosare fără Git), `worktrees/`, `agents/` și `tools/` (agenți, servere de limbaj și adaptoare de depanare instalate), `task-output/`, `mcp/` (programul prin care agenții ajung la instrumentele Dango), `leitstand/` (ordinele de lucru, ciornele și jurnalele Software Factory), `claude-accounts/` și `codex-accounts/` (abonamente suplimentare), `companion/` (conexiunea cu iPhone-ul) |
| `~/Library/Caches/<id>/` | imagini lipite, scripturi de integrare cu shellul, registrul ACP; poate fi șters. `remote/` conține copiile spațiilor de lucru la distanță, pe care Dango le descarcă din nou |
| `~/Library/Logs/<id>/` | `app.log` (erorile cu ora lor, reluat de la zero la 1 MB, cel anterior păstrat ca `app.log.1`), `agent-traffic/` (sesiunile de agent înregistrate, doar cât timp înregistrarea este activată) și `dictation/` (fișierele jurnal ale dictării) |
| `~/Library/Application Support/Lowspeak` și `FluidAudio` | modele locale de dictare, partajate cu Lowspeak |
| `~/Library/WebKit/<id>/` | cookie-uri și date ale site-urilor din fila browserului |
| `<project>/.dango/settings.json` | configurările proprii ale proiectului |
| `<project>/.dango/factory.toml` | configurarea Software Factory pentru proiect și șabloanele sale de prompt din `.dango/factory/` |
| depozitul Git al proiectului | puncte de control, ca commituri sub `refs/ide-checkpoints/`; un push sau fetch obișnuit nu le ia niciodată cu el |
| portchei, serviciul `<id>` | cheile API ale agentului propriu, ale conturilor și ale dictării, tokenuri CI |
| baza dvs. de date iCloud privată, containerul `iCloud.app.dango` | ce afișează aplicația pentru iPhone și comenzile pe care le trimite, cât timp un Mac este conectat; dezactivarea conexiunii șterge intrarea acelui Mac |
| `~/.local/bin/dango` | comanda de terminal, dacă ați instalat-o |

Claude își păstrează propriile sesiuni în `~/.claude/projects`; Dango le citește pentru a relua o sesiune, dar nu le modifică.

## Limitări cunoscute

- **Fără App Sandbox** pentru aplicația însăși, deoarece terminalele, Git, serverele de limbaj și agenții l-ar moșteni; un dosar trebuie să fie de încredere înainte să ruleze ceva din ce configurează. Antigravity și OpenCode nu au un sandbox pe care Dango să-l poată activa.
- **Spațiile de lucru la distanță** nu oferă nici agentul propriu, nici worktree-uri pentru conversații, nici previzualizarea în timp real a paginilor statice.
- **Instrumentele pentru agenți** funcționează în continuare când Dango este închis, și în spațiile de lucru la distanță; o întrebare pentru dvs. așteaptă atunci în conversație. Doar browserul, afișarea fișierelor, serverele de limbaj, testele și depanatorul au nevoie de aplicația deschisă. Ordinele de lucru nu primesc instrumente.
- **Software Factory** are nevoie de bubblewrap (`bwrap`) pe un server Linux, iar worktree-urile sale se află în dosarul de date al aplicației.
- **Aplicația pentru iPhone** nu este încă în App Store, are nevoie de Mac-ul treaz cu Dango pornit și nu are widget și nici tastare tastă cu tastă într-un terminal.
- **Cifrele de consum și defalcarea contextului lui Claude** se bazează pe părți ale protocolului său marcate ca experimentale și sunt ascunse când acestea lipsesc.
- **Derularea înapoi a discuției** funcționează pentru Claude, Codex și OpenCode; la ceilalți agenți se derulează înapoi doar codul.
- **Autentificarea la CI prin browser** este dezactivată; folosiți `gh`, `glab`, un token sau mediul.
- **Gemini CLI nu este oferit:** Google a încheiat autentificarea cu un cont personal și trimite la Antigravity. Conversațiile Gemini anterioare rămân lizibile.

## Compilare din codul sursă

Aveți nevoie de:

- macOS 14 sau o versiune ulterioară cu Xcode Command Line Tools (`xcode-select --install`); Xcode în sine este necesar doar pentru aplicația pentru iPhone și `make icon`.
- Rust așa cum îl indică `rust-toolchain.toml`. `rust` din Homebrew compilează pentru procesorul acestui Mac; compilarea unei versiuni pentru ambele procesoare și aplicația pentru iPhone necesită rustup, care instalează țintele indicate în fișier.
- Copii ale [splat](https://github.com/sventmueller/splat) și [lowspeak](https://github.com/sventmueller/lowspeak) lângă aceasta (`../splat`, `../lowspeak`), fiecare pe ramura sa `main`; workspace-ul preia crate-uri din ele prin cale.
- O copie a [tapa](https://github.com/sventmueller/tapa) lângă aceasta (`../tapa`) nu este necesară; dacă există, `make check` verifică și că Tapa încă se compilează cu crate-urile comune celor două aplicații.
- cmake, pentru fiecare compilare cu dictare (`make run`, `make build`, `make release`), care compilează whisper.cpp. `make check` compilează fără.

| Comandă | Ce face |
|---|---|
| `make run` | compilează aplicația de depanare (`target/debug/Dango Debug.app`) cu iCloud în mediul de dezvoltare și o deschide; pentru aceasta este nevoie de certificatul Apple Development al echipei, așa că folosiți `cargo xtask run` pentru o aplicație de depanare fără iCloud |
| `cargo xtask companion` | compilează aplicația pentru iPhone și o pornește în Simulatorul iPhone; `--device` o instalează pe iPhone-ul dvs. (consultați [Instalarea aplicației pe iPhone](#instalarea-aplicației-pe-iphone)), `--check` rulează clippy pe ea |
| `make build` | compilează aplicația de versiune (`target/release/Dango.app`), semnată cu un certificat local pe care prima compilare îl creează în portcheiul de autentificare; lasă neschimbată versiunea din `Cargo.toml` |
| `make lint` | formatare și clippy; avertismentele îl fac să eșueze |
| `make check` | `lint`, apoi testele crate-urilor modificate și ale celor care depind de ele (`ALL=1`: toate testele); nu are nevoie de portchei, fereastră sau rețea |
| `make test` | `check`, apoi autotestul `probe` și auditul de accesibilitate, de la stânga la dreapta și de la dreapta la stânga, în aplicația reală |
| `make perf` | bugetele de timp, într-o compilare de versiune; relevant doar pe un Mac altfel inactiv |
| `make release` | o repetiție a publicării în `target/release-dry-run/`, semnată cu certificatul local; nu trimite nimic nicăieri |
| `make release-notarized` | `check`, apoi versiunea curentă în `dist/`: semnătură Developer ID, notarizare, fluxul de actualizări semnat cu cheia proprie a aplicației; lasă neschimbată versiunea din `Cargo.toml` |
| `make deploy` | pe un `main` curat, cu sau fără sigiliu CI: notarizează versiunea următoare, o comite în `Cargo.toml` și în fișierele lock, încarcă fișierele versiunii, trimite codul și eticheta versiunii, împreună cu sigiliul CI verde dacă există, apoi publică singur versiunea |

Depanarea și versiunea sunt aplicații separate, cu configurări și date proprii. Compilarea, testarea, autotestele, publicarea și regulile pe care le urmează codul sunt descrise în [docs/development.md](../../../docs/development.md), iar deciziile din spatele lor în [docs/plan.md](../../../docs/plan.md). Notele de versiune sunt [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), traduse lângă fiecare README în `assets/readme/<language>/`.

## Licență

Dango este licențiat sub oricare dintre

- Licența Apache, versiunea 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Licența MIT ([LICENSE-MIT](../../../LICENSE-MIT))

la alegerea dvs.

Dacă nu declarați explicit altfel, orice contribuție trimisă în mod intenționat pentru includere în Dango de către dvs., așa cum este definită în licența Apache-2.0, va fi licențiată dublu ca mai sus, fără termeni sau condiții suplimentare.
