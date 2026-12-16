## Radni prostori na poslužiteljima
- Svaki radni prostor sada se nalazi na točno jednom poslužitelju, onom tvojeg Maca ili na Linux hostu, a svaki klijent prikazuje popis tog poslužitelja: poveži aplikaciju za Mac ili aplikaciju za iPhone s poslužiteljem i njegovi su radni prostori tu, a da ih ne moraš ponovno dodavati.
- I aplikacija za Mac i aplikacija za iPhone stvaraju i uklanjaju radne prostore na poslužitelju. Uklanjanje nikad ne briše mapu radnog prostora; ako u njemu još rade terminali ili agenti, Dango ih navodi i pita prije nego što ih zaustavi.
- Dodavanje poslužitelja i stvaranje radnog prostora sada su odvojeni koraci, pa poslužitelj može započeti prazan. Na iPhoneu novi radni prostor bira mapu u početnoj mapi poslužitelja, može stvoriti novu i traži Face ID ili tvoj kôd prije nego što joj počne vjerovati.
- Na Linuxu `ide-server workspace list|add|remove|rename|trust` radi isto iz naredbenog retka.
- Postojeći radni prostori, pouzdane mape i rasporedi prozora prenose se pri prvom pokretanju.
- U bočnoj traci udaljeni radni prostor umjesto prekidača veze prikazuje svoju adresu kao `ssh://account:folder`, narančasto dok je odspojen i crveno kad veza nije uspjela; Ponovno poveži, Odspoji i Uredi vezu nalaze se u njegovom kontekstualnom izborniku.

## iPhone
- PDF-ovi, slike, Office dokumenti i druge datoteke koje iPhone pregledava ponovno se otvaraju za radne prostore na poslužitelju do kojeg iPhone dopire izravno; prije su stizale samo preko iClouda, koji Linux poslužitelj ne koristi.

## Agenti
- Nakon svakog kruga Dangova vlastitog agenta AI kartica prikazuje “Promijenjene datoteke: N · Pregledaj”: zadrži ili odbaci svaku promjenu, poništi odbacivanje i uredi dio na mjestu dvostrukim klikom.
- Dangov agent više ne može pisati u `.git` niti čitati spremljene vjerodajnice, čak ni uz sve dodijeljene dozvole, i odbija naredbe koje bi izbrisale tvoju početnu mapu, projekt ili disk.
- Naredba ljuske Dangova agenta može zatražiti pristup mreži ili dodatne mape za pisanje samo za tu jednu naredbu; ti to dopuštaš jednom, za nit ili nikako.
- Dangov agent pouzdanije uređuje: više zamjena u jednom koraku, tolerantno podudaranje uvlaka i jasna pogreška kad se datoteka promijenila otkad ju je pročitao. Također pronalazi definicije i reference, preimenuje simbole i primjenjuje radnje koda preko jezičnih poslužitelja.
- Provjereno s Claude Code 2.1.348 i Codex 0.178.0.

## Urednik
- Margina prikazuje promjene pripremljene i nepripremljene za commit u dvije nijanse, a njezin skočni prozor pripremi promjenu, ukloni je iz pripreme ili je vrati.
- Novo okno “Problemi” skuplja dijagnostiku jezičnih poslužitelja i pogreške pronađene u izlazu terminala, po datoteci, s filtriranjem prema ozbiljnosti i izvoru.
- Pojavljivanja simbola ispod pokazivača su istaknuta, čitanja i pisanja u dvije nijanse, a iznad definicija pojavljuju se Code Lens.
- Preimenovanje datoteke u stablu datoteka ažurira importe koji se na nju pozivaju, gdje to jezični poslužitelj podržava.
- Kopiraj poveznicu na trenutačni redak ili na commit za GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps i sourcehut.
- Način rada Vim prepoznaje funkcije, klase, komentare i uvlake kao tekstualne objekte.
- Prilagođeni zadaci s varijablama iz `tasks.json` u projektu ili za sve projekte, s “Pokreni zadatak…” i “Ponovno pokreni zadnji zadatak”; `.vscode/tasks.json` može se uvesti.
- Program za otklanjanje pogrešaka mijenja varijable dok je program zaustavljen i dovršava unos u svojoj konzoli, gdje to adapter podržava.

## Git
- Push, pull i fetch traže lozinku ili zaporku u listu kad je Gitu potrebna, a HTTPS lozinku mogu čuvati u privjesku ključeva.
- Kad se promijenilo manje od 500 datoteka, Git čita stanje samo tih datoteka, što velike repozitorije održava brzima.

## Projekti
- U pouzdanim mapama Dango učitava okruženje iz `direnv` (`.envrc`) i `mise` (`mise.toml`) za terminale, zadatke i jezične poslužitelje.
- Kad nije instaliran odgovarajući Node, Dango nudi preuzimanje provjerene LTS verzije za jezične poslužitelje za JavaScript i TypeScript te za program za otklanjanje pogrešaka.

## Pouzdanost
- Dango primijeti kad zastane ili se neočekivano zatvorio, zapiše to u svoj zapisnik i pri sljedećem pokretanju ponudi izvješće; sve ostaje na tvojem Macu.
- Izlaz više ne čeka iza poruke o pogrešci o radnom prostoru koja se pojavi dok se Dango zatvara.
- Poništavanje preimenovanja u više datoteka odmah nakon njega vraća i datoteke koje nisu otvorene.
- Terminal više ne prestaje crtati kad nekoliko prozora u istom trenutku zatraži svoj font.
- Preimenovane naredbe u tvojim vlastitim tipkovničkim prečacima prenose se automatski.
- Nakon što se dvostrukim klikom u stablu datoteka otvori datoteka, sljedeći se klik više ne gubi: kartice PDF-ova, Word dokumenata i arhiva ponovno se zatvaraju prvim klikom na gumb za zatvaranje.
