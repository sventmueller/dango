## Delovni prostori na strežnikih
- Vsak delovni prostor je zdaj na natanko enem strežniku, lastnem strežniku vašega Maca ali gostitelju z Linuxom, in vsak odjemalec prikazuje seznam tega strežnika: povežite aplikacijo za Mac ali aplikacijo za iPhone s strežnikom in njegovi delovni prostori so tam, ne da bi jih znova dodajali.
- Aplikacija za Mac in aplikacija za iPhone obe ustvarjata in odstranjujeta delovne prostore na strežniku. Odstranitev delovnega prostora nikoli ne izbriše njegove mape; če v njem še tečejo terminali ali agenti, jih Dango navede in vas vpraša, preden jih ustavi.
- Dodajanje strežnika in ustvarjanje delovnega prostora sta zdaj ločena koraka, zato je strežnik lahko na začetku prazen. Na iPhonu novi delovni prostor izbere mapo v domači mapi strežnika, lahko ustvari novo in zahteva Face ID ali vašo kodo, preden ji zaupa.
- V Linuxu `ide-server workspace list|add|remove|rename|trust` naredi isto iz ukazne vrstice.
- Obstoječi delovni prostori, zaupanja vredne mape in postavitve oken se ob prvem zagonu prenesejo.
- V stranski vrstici oddaljeni delovni prostor namesto stikala za povezavo prikaže svoj naslov kot `ssh://account:folder`, oranžno, ko ni povezan, in rdeče, ko povezava ni uspela; Znova poveži, Prekini povezavo in Uredi povezavo so v njegovem kontekstnem meniju.

## iPhone
- PDF-ji, slike, dokumenti Office in druge datoteke, ki jih iPhone prikaže v predogledu, se znova odpirajo za delovne prostore na strežniku, ki ga iPhone doseže neposredno; prej so prihajali le prek iClouda, ki ga strežnik z Linuxom ne uporablja.

## Agenti
- Po vsaki potezi Dangovega lastnega agenta zavihek AI prikaže »Spremenjene datoteke: N · Preglej«: vsako spremembo obdržite ali zavrzite, zavrženje razveljavite in del uredite kar na mestu z dvoklikom.
- Dangov agent ne more več pisati v `.git` ali brati shranjenih poverilnic, niti ko so odobrena vsa dovoljenja, in zavrne ukaze, ki bi izbrisali vašo domačo mapo, projekt ali disk.
- Ukaz lupine Dangovega agenta lahko zahteva dostop do omrežja ali dodatne zapisljive mape za ta en ukaz; dovolite ga enkrat, za nit ali sploh ne.
- Dangov agent ureja zanesljiveje: več zamenjav v enem koraku, prizanesljivo ujemanje zamikov in jasna napaka, ko se je datoteka spremenila, odkar jo je prebral. Prek jezikovnih strežnikov tudi najde definicije in sklice, preimenuje simbole in uporabi dejanja kode.
- Preverjeno s Claude Code 2.1.348 in Codex 0.178.0.

## Urejevalnik
- Rob prikazuje spremembe, pripravljene za commit, in nepripravljene spremembe v dveh odtenkih, njegovo pojavno okno pa spremembo pripravi za commit, prekliče pripravo ali jo obnovi.
- Novo podokno Težave zbira diagnostiko jezikovnih strežnikov in napake, najdene v izhodu terminala, po datotekah, z možnostjo filtriranja po resnosti in viru.
- Pojavitve simbola pod kazalko so poudarjene, branja in pisanja v dveh odtenkih, nad definicijami pa se prikažejo code lens.
- Preimenovanje datoteke v drevesu datotek posodobi uvoze, ki se nanjo sklicujejo, kjer to jezikovni strežnik podpira.
- Kopirajte povezavo do trenutne vrstice ali do commita za GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps in sourcehut.
- Način Vim pozna funkcije, razrede, komentarje in zamike kot besedilne objekte.
- Opravila po meri s spremenljivkami iz `tasks.json` v projektu ali za vse projekte, z ukazoma Zaženi opravilo in Ponovi zadnje opravilo; `.vscode/tasks.json` je mogoče uvoziti.
- Razhroščevalnik med ustavitvijo spreminja spremenljivke in dopolnjuje vnos v svoji konzoli, kjer to adapter podpira.

## Git
- Push, pull in fetch zahtevajo geslo ali geslo s frazo v listu, ko ga Git potrebuje, in lahko geslo HTTPS hranijo v verigi ključev.
- Ko se je spremenilo manj kot 500 datotek, Git prebere stanje le teh datotek, zaradi česar se veliki repozitoriji še naprej hitro odzivajo.

## Projekti
- V zaupanja vrednih mapah Dango naloži okolje iz `direnv` (`.envrc`) in `mise` (`mise.toml`) za terminale, opravila in jezikovne strežnike.
- Ko ni nameščena ustrezna različica Node, Dango ponudi prenos preverjene različice LTS za jezikovna strežnika JavaScript in TypeScript ter za razhroščevalnik.

## Zanesljivost
- Dango opazi, ko se obesi ali se nepričakovano konča, to zapiše v svoj dnevnik in ob naslednjem zagonu ponudi poročilo; vse ostane na vašem Macu.
- Zapiranje ne čaka več za sporočilom o napaki glede delovnega prostora, ki se prikaže, medtem ko se Dango zapira.
- Razveljavitev preimenovanja v več datotekah takoj po njem povrne tudi datoteke, ki niso odprte.
- Terminal ne preneha več risati, ko več oken hkrati zahteva svojo pisavo.
- Preimenovani ukazi v vaših lastnih bližnjicah na tipkovnici se prenesejo samodejno.
- Ko dvoklik v drevesu datotek odpre datoteko, se naslednji klik ne izgubi več: zavihki datotek PDF, dokumentov Word in arhivov se znova zaprejo ob prvem kliku na gumb za zapiranje.
