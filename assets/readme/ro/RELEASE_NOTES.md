## Editor
- Shift-Tab reduce cu un nivel indentarea liniilor pe care le atinge, păstrează o selecție de linii întregi și este un singur pas de infirmare, ca Tab; liniile goale dintr-o selecție rămân neschimbate, astfel încât Shift-Tab anulează efectul lui Tab.
- Enter indentează după cuvintele care deschid un bloc, iar cuvintele care îl închid revin la adâncimea începutului său; în Python, linia de după `return`, `pass`, `raise`, `break` sau `continue` revine cu un nivel.
- CSS, SCSS și Less sunt colorate complet: selectori, proprietăți, valori, unități și reguli @ precum `@font-face`. Lua își ia culorile de la serverul său de limbaj acolo unde niciun lexer nu îl colorează.
- Formatarea cu un server de limbaj sau cu Prettier-ul proiectului păstrează cursorul și selecția pe caracterele pe care nu le modifică și păstrează sfârșitul de linie de la finalul fișierului; „Formatați documentul” și „Redenumiți” sunt oferite doar acolo unde un server sau Prettier le poate executa.
- Un fișier se deschide cu cursorul la început; un fișier Latin-1 spune de ce se deschide doar pentru citire; bara unui fișier modificat sau șters în afara Dango își păstrează butoanele la marginea din dreapta.
- Tastarea la mai multe cursoare se infirmă la fel ca tastarea la unul singur, un spațiu dublu în cod nu se mai transformă în punct, iar ⌥⇧F formatează documentul în loc să tasteze „Ï”.
- Blame la sfârșitul liniei apare imediat ce cursorul ajunge acolo, nu doar după ce linia este editată, iar în modul restricționat culorile sintaxei apar imediat.
- Previzualizarea Markdown afișează întregul document după „Mergeți la definiție”, nu doar titlul său.

## Servere de limbaj
- Informațiile afișate la trecerea cursorului arată codul, titlurile, evidențierile și caracterele HTML ca atare, fără backticks, asteriscuri sau `&lt;`; un clic pe cuvântul de sub o fereastră de informații deschisă plasează cursorul, iar fereastra dispare când o infirmare îi modifică textul.
- Mesajul de eroare apare când indicatorul se oprește pe problemă, nu doar când săriți la ea.
- Ajutorul pentru semnături se deschide după ce o completare lasă cursorul în interiorul unui apel, urmează cursorul când o sugestie inline dinaintea lui își schimbă lățimea, își afișează documentația ca text formatat, ține pasul când tastați mai repede decât răspunde serverul și funcționează în Java.
- Listele de completare se închid când cursorul se mută în altă parte, iar un fișier cu două servere, precum CSS cu Emmet, listează intrările celui de-al doilea server când primul nu are niciuna. Completările Lua își inserează parantezele și substituenții, iar Lua afișează sugestii inline.
- Remedierile rapide omit refactorizările pe care serverul le dezactivează; remedierile serverului CSS se aplică; redenumirea cu gopls și clangd ajunge la fișiere pe care niciun editor nu le are deschise, și a doua oară.
- „Deschidere rapidă” găsește simboluri cu `#` cât timp rulează serverul unui editor, merge la `file:line`, găsește fișierele urmărite de Git deși le acoperă o regulă de ignorare și deschide un simbol ales cu numele selectat; „Înapoi” după „Mergeți la definiție” într-un fișier nou deschis face un singur pas.
- Bara de stare oferă instalarea serverului principal lipsă pentru HTML și CSS, nu a unui al doilea.

## Rulare, testare și depanare
- Ieșirea testelor din go test și nextest se citește ca text, iar „Ieșirea rulării testelor” se deschide la început; un test oprit de utilizator nu mai contează ca eșuat.
- „Găsiți testele” cu nextest listează testele; un dosar fără instrument de testare sau unul al cărui instrument nu poate lista (Python fără pytest) spune de ce, în loc să afișeze un panou gol; după o simplă listare, panoul spune „Niciun test rulat încă”.
- „Depanați testul” compilează programul de test Rust al pachetului propriu al testului și oprește o singură dată un test Python eșuat, nu din nou la ieșirea din pytest.
- Depanatorul se oprește la un panic Rust cu toolchainurile actuale, afișează ieșirea programelor Go, ține mesajele adaptorului separat de ieșirea programului și rămâne receptiv la 200.000 de linii de ieșire.
- Două variabile cu același nume apar fiecare pe propriul rând; un adaptor de depanare lipsă numește limbajul; un `launch.json` modificat apare imediat în meniu, iar configurația aleasă apare în meniul său.
- Pictograma de test din margine nu mai este tăiată, iar un clic pe ea rulează testul în loc să seteze un punct de întrerupere.

## Agenți
- Panoul agenților spune „Nicio sesiune încă” și oferă o cale de a porni una cât timp un dosar nu are niciuna.
- După derularea înapoi, un singur fișier este anunțat ca „1 fișier restabilit”, o discuție apare o singură dată sub „Continuați”, o eroare OpenCode apare o singură dată, iar o filă Codex sau OpenCode derulată înapoi revine după o repornire cu propriul agent.
- O sesiune Claude reluată păstrează ora proprie a fiecărei intrări; o sesiune Claude redenumită și o filă IA arhivată, dar deschisă, revin după reporniri; o pornire eșuată a lui Claude își afișează eroarea o singură dată.
- Câmpul de intrare IA preia selecția curentă a editorului după o schimbare de filă, iar o eroare OpenCode nu mai oferă autentificarea la Claude.
- Într-o filă Claude, /mcp deschide suprapunerea MCP, iar un simplu /config deschide configurările; numele lungi din suprapunerile agenților se încadrează pe mai multe rânduri în loc să fie trunchiate.

## Software Factory
- Bara de stații a unui ordin de lucru este la fel de lată ca stațiile sale, consideră „Acceptare” atinsă imediat ce s-a acceptat, iar indicația sa „acum 9 min” continuă să numere cât timp nu rulează niciun ordin de lucru.
- Formularul „Ordin de lucru nou” încape în fereastră fără să o lățească, arată cu gri ce mai lipsește până când introduceți ceva, iar câmpul său gol „Comandă de control” păstrează ce tastați.
- Butoanele clasamentului sunt active doar acolo unde fac ceva, iar butonul de confirmare al configurării arată ca acțiune principală doar după ce face ceva.

## Fișiere, file și ferestre
- Panoul Fișiere spune „Dosarul nu a fost găsit” când dosarul deschis este redenumit sau șters și îl listează din nou imediat ce revine; un dosar fără drept de citire spune acest lucru; un dublu clic păstrează un fișier în propria filă.
- Clicurile pe bara de file ajung la fila de sub indicator după o repornire cu spații de lucru restaurate sau după ce un fișier este deschis într-un spațiu de lucru din fundal, iar filele își păstrează pictogramele; o filă din fundal afișează modificările nesalvate.
- O filă nouă deschisă din „+” apare acolo unde se află acum fereastra; „Comasați toate ferestrele” comasează fiecare fereastră cu conținutul ei; ⌘W închide configurările și fereastra registrului ACP.
- Spațiile de lucru restaurate la pornire își păstrează ordinea filelor și readuc filele cu imagini, PDF-uri și desene; întrebarea de încredere a unui spațiu de lucru din fundal așteaptă până când acesta trece în față.
- Înlocuirea în proiect ajunge la fișierele a căror filă restaurată nu a fost încă afișată, iar paleta de comenzi se deschide în fila curentă în fața barei laterale și a inspectorului.

## Terminal și Git
- „⋯ linii ascunse: 3” al unui bloc restrâns se extinde la un clic, iar bara unui bloc de comandă nu mai acoperă comanda.
- După o schimbare de ramură refuzată, panoul Git afișează ramura curentă; infirmarea unui mesaj de commit scris de IA îi elimină și nota.

## Configurări
- Prețurile și bugetele apar cu virgulă zecimală acolo unde regiunea dvs. o folosește; fereastra de configurări deschisă afișează imediat modificările făcute pe alt Mac, în meniuri sau în bara laterală.
- „Regulile salvate ale lui Claude” își afișează complet coloana „Se aplică pentru”.

## Aplicație
- Redeschiderea Dango imediat după închiderea aplicației o pornește, în loc să afișeze o fereastră care dispare imediat; închiderea nu mai raportează sfârșitul conexiunii unui spațiu de lucru la distanță, iar dialogul pentru modificări nesalvate numește un singur fișier și spune „Salvați”.
- După ce aveți încredere într-un dosar, bara de stare nu mai spune că propunerile rulează doar în dosarele de încredere.
- Dialogul de conectare la distanță spune că Git, testele, containerele și depanatorul rulează pe server după ce permiteți acest lucru, iar panoul Containere menține la zi vechimea unui container.
- Textele în engleză scriu „…” fără spațiu înainte, ca macOS, iar în limbile scrise de la dreapta la stânga săgețile arborelui de fișiere și ale căutării indică direcția corectă.
- JSON este citit cu serde_json 1.0.157, care remediază două vulnerabilități publicate la parsarea datelor de intrare nesigure.
