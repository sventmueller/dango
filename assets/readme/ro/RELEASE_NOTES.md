## Editor
- Prettier vă modifică textul doar dacă a citit întregul fișier și a răspuns complet; altfel textul rămâne cum era, iar Dango vă spune de ce. Formatarea este calculată în fundal și aplicată ca un singur pas de infirmare, iar ce tastați între timp nu este niciodată suprascris.
- Formatarea unui fișier mare și infirmarea unei redenumiri în mai multe fișiere ocupă mult mai puțină memorie: formatarea unui fișier de 6 MB are nevoie la vârf de aproximativ o treime mai puțin.
- Diagnosticele, culorile semantice și structura țin pasul cu tastarea la începutul unui fișier mare, fără a muta fiecare marcaj pe rând.
- Înlocuirea în proiect și modificările serverelor de limbaj în mai multe fișiere își caută fișierele în afara firului principal și, înainte de aplicare, verifică din nou că fiecare fișier este neschimbat și că dosarul său este în continuare de încredere, astfel încât puteți tasta în continuare, iar modificările nesalvate se păstrează.

## Agenți și terminale
- În timp ce un agent transmite în flux, un terminal afișează ieșire și sosesc diagnostice, tastarea și clicurile dvs. au prioritate; actualizările din fundal așteaptă cel mult câteva cadre și continuă să avanseze.
- Editoarele, filele IA și terminalele închise își eliberează memoria imediat, iar istoricul agenților și modul copiere al terminalului nu mai păstrează o a doua copie a ceea ce afișează.

## Docker, Git și Prettier
- O ieșire trunchiată sau mai mare decât limita sa contează ca eroare în loc de succes parțial, iar un program care își ține ieșirea deschisă este oprit la expirarea termenului său.

## Configurări
- O configurare modificată are efect de îndată ce este salvată; dacă salvarea eșuează, valoarea anterioară rămâne peste tot.

## Dango Server
- Mesajele dintre Dango și server, precum și ieșirea terminalelor sunt limitate nu doar ca număr, ci și ca dimensiune, astfel încât o conexiune lentă nu poate umple memoria, iar oprirea unei sesiuni ajunge întotdeauna la destinație.
- Pentru fiecare tip de cerere este stabilit explicit dacă poate veni prin rețea.

## iPhone
- La cererile de permisiune ale sesiunilor Claude puteți răspunde de pe iPhone cu orice opțiune oferită de card, cum ar fi permiterea unei comenzi pentru întreaga sesiune, chiar înainte ca agentul să-și fi numit sesiunea.
