## Software Factory
- „Ordin de lucru nou…” deschide o filă de ciornă în locul unei foi mici. Descrieți obiectivul în același câmp de scriere ca în fila IA, cu Markdown, și puteți trage sau lipi fișiere, imagini și text; aplicația păstrează copii ale lor împreună cu ordinul de lucru și verifică atașamentele text pentru secrete înainte de a porni.
- Alegeți singuri fluxul: la „Cu planificare”, un planificator scrie întâi specificația, iar „Direct” începe construirea imediat.
- Cu planificare, planificatorul vă poate pune întrebări, la care răspundeți în filă, sau poate împărți un obiectiv mare în două până la opt ordine parțiale. Le puteți combina, elimina sau comenta înainte să fie create; un ordin parțial care depinde de altul așteaptă până când acela a fost preluat și pornește apoi pe noua stare.
- Fila ordinului de lucru arată ce se întâmplă acum: runda, timpul, costul și ultimele apeluri de instrumente. Întrebările constructorului își arată textul cu un câmp de răspuns, cererile de permisiune arată comanda cu „Permiteți” și „Refuzați”.
- Evaluați diff-ul chiar în filă: acceptați sau renunțați la fiecare fragment, marcați fișierele ca văzute și vedeți constatările evaluatorului lângă fragmentul lor.
- Raportul de verificare are două niveluri: întâi criteriile, controalele trecute și costul, iar restul sub „Detalii”.
- Un proiect fără comenzi de verificare confirmate începe cu o configurare care le detectează, vă lasă să alegeți ce se copiază în plus și face o rulare de probă într-un worktree propriu; doar o rulare de probă reușită confirmă configurarea.
- Denumiri mai clare: „Raport de verificare”, „Controale”, „Căi permise” și „Asistent”. Prezentarea generală goală explică cei patru pași ai unui ordin de lucru.

## Filă IA
- În filele Claude, un subagent sau o comandă shell care rulează mai mult de 10 secunde trece în fundal, astfel încât discuția continuă cât timp lucrează.
- Linkul către lucrul din fundal apare doar în filele Claude, singurele în care are vreun efect.
- O comandă Codex refuzată de sandbox apare acum ca un card de comandă separat, și atunci când Codex a rulat-o dintr-un script.
- Cu un abonament Claude, o discuție golită nu mai arată costuri în dolari.

## Spații de lucru
- Fila de bun venit a unui spațiu de lucru este pagina de start a proiectului: numele, calea, ramura, fișierele modificate și starea CI, „Începeți” cu conversație IA nouă, terminal, „Deschidere rapidă…” și ordin de lucru, și „Continuați” cu cele mai recente sesiuni de agent ale dosarului.
- La pornire, fereastra apare după o jumătate de secundă, și cu multe spații de lucru: spațiile de lucru din afara ecranului revin imediat după aceea.
- Selecția din lista de spații de lucru rămâne gri când lista are focalizarea tastaturii.

## Editor
- Sugestiile inline ale rust-analyzer apar imediat ce acesta a încărcat proiectul, fără să fie nevoie să derulați sau să tastați mai întâi.
