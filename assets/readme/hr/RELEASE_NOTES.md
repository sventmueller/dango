## Urednik
- Shift-Tab smanjuje uvlaku redaka koje dotakne za jednu razinu, zadržava odabir cijelih redaka i jedan je korak poništavanja, kao i Tab; prazni retci u odabiru ostaju kakvi jesu, pa Shift-Tab poništava Tab.
- Enter uvlači redak nakon riječi koje otvaraju blok, a riječi koje ga zatvaraju vraćaju se na dubinu njegova početka; u Pythonu se redak nakon `return`, `pass`, `raise`, `break` ili `continue` vraća za jednu razinu.
- CSS, SCSS i Less sada su u potpunosti obojeni: selektori, svojstva, vrijednosti, jedinice i at-pravila poput `@font-face`. Lua preuzima boje od svojeg jezičnog poslužitelja ondje gdje ga nijedan lekser ne boji.
- Formatiranje jezičnim poslužiteljem ili Prettierom projekta zadržava kursor i odabir na znakovima koje ne mijenja te zadržava prijelom retka na kraju datoteke; “Formatiraj dokument” i “Preimenuj” nude se samo ondje gdje ih poslužitelj ili Prettier mogu izvesti.
- Datoteka se otvara s kursorom na početku; datoteka u kodiranju Latin-1 kaže zašto se otvara samo za čitanje; traka datoteke koja je promijenjena ili izbrisana izvan aplikacije Dango zadržava svoje tipke uz desni rub.
- Tipkanje na više kursora poništava se kao tipkanje na jednom, dvostruki razmak u kodu više se ne pretvara u točku, a ⌥⇧F formatira dokument umjesto da upiše “Ï”.
- Blame na kraju retka prikazuje se čim kursor dođe onamo, a ne tek nakon uređivanja retka, a u ograničenom načinu rada boje sintakse prikazuju se odmah.
- Markdown pregled nakon “Idi na definiciju” prikazuje cijeli dokument, a ne samo njegov naslov.

## Jezični poslužitelji
- Informacije pri prelasku pokazivačem prikazuju kod, naslove, naglaske i HTML znakove kao takve, bez obrnutih apostrofa, zvjezdica ili `&lt;`; klik na riječ ispod otvorenih informacija postavlja kursor, a informacije nestaju kad poništavanje promijeni njihov tekst.
- Poruka o pogrešci prikazuje se kad pokazivač miruje na problemu, a ne tek kad skočite na njega.
- Pomoć za potpise otvara se kad dovršavanje ostavi kursor unutar poziva, prati kursor kad umetnuti savjet ispred njega promijeni širinu, prikazuje svoju dokumentaciju kao oblikovani tekst, drži korak kad tipkate brže nego što poslužitelj odgovara i radi u Javi.
- Popisi dovršavanja zatvaraju se kad se kursor pomakne drugamo, a datoteka s dva poslužitelja, poput CSS-a s Emmetom, prikazuje stavke drugog poslužitelja kad prvi nema nijednu. Dovršavanja za Lua umeću svoje zagrade i rezervirana mjesta, a Lua prikazuje umetnute savjete.
- Brzi popravci izostavljaju refaktoriranja koja poslužitelj onemogućuje; popravci CSS poslužitelja primjenjuju se; preimenovanje s gopls i clangd doseže datoteke koje nijedan urednik nema otvorene, i drugi put.
- “Brzo otvaranje” pronalazi simbole s `#` dok radi poslužitelj nekog urednika, skače na `file:line`, pronalazi datoteke koje Git prati iako ih pokriva pravilo zanemarivanja te otvara odabrani simbol s označenim imenom; “Natrag” nakon “Idi na definiciju” u novootvorenu datoteku traje jedan korak.
- Statusna traka za HTML i CSS nudi instalaciju glavnog poslužitelja koji nedostaje umjesto drugoga.

## Pokretanje, testiranje i otklanjanje pogrešaka
- Izlaz testova iz go test i nextesta čita se kao tekst, a “Izlaz pokretanja testova” otvara se na početku; test koji korisnik zaustavi više se ne broji kao neuspješan.
- “Pronađi testove” s nextestom navodi testove; mapa bez alata za testiranje ili s alatom koji ne može navesti testove (Python bez pytesta) kaže zašto umjesto da prikaže prazno okno; nakon samog navođenja okno prikazuje “Još nisu pokrenuti testovi”.
- “Otklanjanje pogrešaka u testu” gradi Rust testni program paketa kojemu test pripada i zaustavlja neuspješan Python test jednom, a ne ponovno pri izlasku iz pytesta.
- Program za otklanjanje pogrešaka zaustavlja se na Rust panicu s aktualnim alatnim lancima, prikazuje izlaz Go programa, odvaja poruke adaptera od izlaza programa i ostaje responzivan uz 200.000 redaka izlaza.
- Dvije varijable istog imena prikazuju se svaka u svojem retku; adapter za otklanjanje pogrešaka koji nedostaje navodi jezik; promijenjeni `launch.json` odmah se prikazuje u izborniku, a odabrana konfiguracija vidi se u svojem izborniku.
- Ikona testa na margini više nije odrezana, a klik na nju pokreće test umjesto da postavi prekidnu točku.

## Agenti
- Okno agenata prikazuje “Još nema sesija” i nudi način da se pokrene sesija dok mapa nema nijednu.
- Nakon premotavanja pojedinačna datoteka navodi se kao “Vraćena 1 datoteka”, razgovor se prikazuje jednom pod “Nastavi”, pogreška OpenCodea prikazuje se jednom, a premotana kartica Codexa ili OpenCodea vraća se nakon ponovnog pokretanja sa svojim agentom.
- Nastavljena sesija Claudea zadržava vrijeme svakog unosa; preimenovana sesija Claudea i arhivirana, ali otvorena AI kartica vraćaju se nakon ponovnih pokretanja; neuspjelo pokretanje Claudea prikazuje svoju pogrešku jednom.
- AI polje za unos nakon promjene kartice preuzima trenutačni odabir urednika, a pogreška OpenCodea više ne nudi prijavu u Claude.
- U kartici Claudea /mcp otvara prekrivni prozor MCP-a, a samo /config otvara postavke; duga imena u prekrivnim prozorima agenata prelamaju se umjesto da budu odrezana.

## Software Factory
- Traka faza radnog naloga široka je koliko i njegove faze, broji fazu “Prihvaćanje” dosegnutom čim je nalog prihvaćen, a njezin “prije 9 min” nastavlja teći i dok nijedan radni nalog ne radi.
- Obrazac “Novi radni nalog” stane u prozor bez proširivanja, sivo prikazuje što još nedostaje dok nešto ne unesete, a njegovo prazno polje “Naredba provjere” zadržava ono što tipkate.
- Tipke ljestvice prioriteta omogućene su samo ondje gdje nešto čine, a tipka za potvrdu postavljanja izgleda kao glavna tek kad nešto čini.

## Datoteke, kartice i prozori
- Okno Datoteke prikazuje “Mapa nije pronađena” kad se otvorena mapa preimenuje ili izbriše i ponovno je navodi čim se vrati; mapa bez prava čitanja to i kaže; dvoklik zadržava datoteku u njezinoj vlastitoj kartici.
- Klikovi na traku kartica pogađaju karticu ispod pokazivača nakon ponovnog pokretanja s vraćenim radnim prostorima ili nakon otvaranja datoteke u radnom prostoru u pozadini, a kartice zadržavaju svoje ikone; kartica u pozadini prikazuje nespremljene promjene.
- Nova kartica iz “+” otvara se ondje gdje prozor sada stoji; “Spoji sve prozore” spaja svaki prozor s njegovim sadržajem; ⌘W zatvara postavke i prozor ACP registra.
- Radni prostori vraćeni pri pokretanju zadržavaju redoslijed kartica i vraćaju kartice slika, PDF-ova i crteža; pitanje o povjerenju za radni prostor u pozadini čeka dok on ne dođe naprijed.
- Zamjena u projektu doseže datoteke čija vraćena kartica još nije bila prikazana, a paleta naredbi otvara se ispred rubnog stupca i Inspektora u trenutačnoj kartici.

## Terminal i Git
- “⋯ skriveni redci: 3” sažetog bloka proširuje se klikom, a traka bloka naredbe više ne prekriva naredbu.
- Nakon odbijene promjene grane okno Git prikazuje trenutačnu granu; poništavanje poruke commita koju je napisao AI uklanja i njezinu napomenu.

## Postavke
- Cijene i budžeti prikazuju se s decimalnim zarezom ondje gdje ga koriste vaše regionalne postavke; otvoreni prozor postavki odmah prikazuje promjene napravljene na drugom Macu, u izbornicima ili u rubnom stupcu.
- “Claudeova spremljena pravila” u cijelosti prikazuju stupac “Vrijedi za”.

## Aplikacija
- Ponovno otvaranje aplikacije Dango odmah nakon izlaska pokreće je, umjesto da prikaže prozor koji odmah nestane; izlazak više ne javlja kraj veze udaljenog radnog prostora, a dijaloški okvir za nespremljene promjene imenuje pojedinačnu datoteku i nudi “Spremi”.
- Nakon što vjerujete mapi, statusna traka više ne kaže da prijedlozi rade samo u pouzdanim mapama.
- Dijaloški okvir za udaljenu vezu kaže da Git, testovi, kontejneri i program za otklanjanje pogrešaka rade na poslužitelju čim to dopustite, a okno Kontejneri održava starost kontejnera ažurnom.
- Engleski tekstovi pišu “…” bez razmaka ispred, kao macOS, a u jezicima koji se pišu zdesna nalijevo strelice stabla datoteka i pretrage pokazuju u pravom smjeru.
- JSON se čita sa serde_json 1.0.157, koji ispravlja dvije objavljene ranjivosti pri raščlanjivanju nepouzdanog unosa.
