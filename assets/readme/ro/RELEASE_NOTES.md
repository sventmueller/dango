## Editor
- Textul tastat în timp ce un fișier este salvat nu se mai poate pierde după o terminare neașteptată: copia de recuperare este eliminată abia când documentul este salvat cu adevărat, iar o activitate de copiere mai veche nu poate nici șterge o copie mai nouă, nici readuce una eliminată.
- Salvarea ajunge întotdeauna la capăt: când discul este ocupat sau indisponibil, Dango reîncearcă un timp limitat fără să se blocheze, apoi vă spune de ce și păstrează modificările nesalvate în editor, în loc să rămână agățat sau să raporteze succes.
- Deschiderea și salvarea fișierelor au prioritate față de previzualizări și de întreținerea din fundal, astfel încât o previzualizare Markdown lentă sau un dosar foarte ocupat nu mai întârzie ⌘S; configurările și aranjamentele ferestrelor nu mai sunt scrise pe firul principal când discul este ocupat.
- Mergeți la definiție, Găsiți utilizările și lista de simboluri își pregătesc rezultatele în afara firului principal, caută fiecare rând direct în loc să recitească fișierul și ignoră răspunsurile care sosesc după ce ați tastat sau ați schimbat fila.
- La acceptarea unei propuneri a predicției se înlocuiește doar partea modificată a documentului, iar verificarea secretelor înainte de trimiterea textului către un furnizor extern se aplică acum exact textului trimis, chiar și când un fișier este redeschis cu alt conținut.

## Agenți
- Atașarea fișierelor la un mesaj nu le mai citește pe firul principal; fișierele mari și extrasele de rânduri sunt citite doar cât este nevoie, iar atașamentele își păstrează ordinea, oricât ar dura fiecare.
- Cheile API sunt citite din portchei în momentul folosirii, în loc să rămână în memorie pe toată durata sesiunii, apoi sunt șterse din memorie și lăsate în afara rezultatelor de diagnosticare.
- Dango urmărește câtă memorie ocupă terminalele, editoarele, istoricele agenților și imaginile sale și, când memoria se împuținează, eliberează datele filelor care nu au mai fost vizibile de o vreme, fără să atingă istoricul, derularea înapoi, selecțiile sau textul nesalvat.

## Securitate
- Încrederea într-un proiect urmează acum dosarul către care indică un link: un link mutat în alt dosar este verificat din nou, iar un fișier de încredere ilizibil blochează modificările în loc să fie suprascris.

## Dango Server
- Cererile către agenți primesc întotdeauna un răspuns: o pornire eșuată, o terminare neașteptată în timpul unei cereri sau o conexiune pierdută încheie cererile în așteptare cu un motiv clar, un proces nou preia lucrul și nicio comandă nu rulează de două ori; coada are o dimensiune limitată și păstrează întotdeauna loc pentru oprirea unei sesiuni.

## iPhone
- O conversație contează ca fiind în lucru cât timp rulează agenții ei din fundal, chiar și după ce propriul ei răspuns s-a încheiat.
- Rulările și joburile CI omise, anulate sau încheiate fără rezultat apar ca atare, cu gri, în loc să apară reușite, iar un job omis spune că nu are jurnal în loc să susțină că depozitul nu există.
- Ciornele Software Factory pot fi afișate, editate, pornite și eliminate pe iPhone; o filă de ciornă deschisă preia modificările făcute pe iPhone, iar iPhone-ul se conectează la un server repornit în loc de cel învechit.
