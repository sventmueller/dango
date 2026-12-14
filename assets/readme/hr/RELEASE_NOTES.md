## Urednik
- Tekst koji upišete dok se datoteka sprema više se ne može izgubiti nakon rušenja: kopija za oporavak uklanja se tek kad je dokument stvarno spremljen, a stariji posao kopiranja ne može ni izbrisati noviju kopiju ni vratiti uklonjenu.
- Spremanje uvijek dođe do kraja: kad je disk zauzet ili nedostupan, Dango ograničeno vrijeme pokušava ponovno bez zamrzavanja, zatim vam kaže zašto i zadržava nespremljene promjene u uređivaču umjesto da zastane ili javi uspjeh.
- Otvaranje i spremanje datoteka imaju prednost pred pretpregledima i održavanjem u pozadini, pa spori Markdown pretpregled ili zauzeta mapa više ne zadržavaju ⌘S; postavke i rasporedi prozora više se ne zapisuju na glavnoj niti kad je disk zauzet.
- Idi na definiciju, Pronađi upotrebe i popis simbola pripremaju rezultate izvan glavne niti, svaki redak dohvaćaju izravno umjesto ponovnog čitanja datoteke i zanemaruju odgovore koji stignu nakon što ste tipkali ili promijenili karticu.
- Kad prihvatite prijedlog predviđanja, zamjenjuje se samo promijenjeni dio dokumenta, a provjera tajnih podataka prije slanja teksta vanjskom pružatelju sada se odnosi točno na tekst koji se šalje, čak i kad se datoteka ponovno otvori s drugim sadržajem.

## Agenti
- Prilaganje datoteka poruci više ih ne čita na glavnoj niti; velike datoteke i izvaci redaka čitaju se samo koliko je potrebno, a privici zadržavaju redoslijed bez obzira na to koliko koji traje.
- API ključevi čitaju se iz privjeska ključeva u trenutku korištenja umjesto da ostaju u memoriji cijelu sesiju, nakon toga brišu se iz memorije i izostavljaju iz dijagnostičkog ispisa.
- Dango prati koliko memorije zauzimaju njegovi terminali, uređivači, tijekovi agenata i slike, a pri nedostatku memorije oslobađa podatke kartica koje neko vrijeme nisu bile vidljive, ne dirajući povijest, pomicanje unatrag, odabire ni nespremljeni tekst.

## Sigurnost
- Povjerenje u projekt sada prati mapu na koju pokazuje poveznica: poveznica premještena u drugu mapu ponovno se provjerava, a nečitljiva datoteka povjerenja blokira promjene umjesto da bude prebrisana.

## Dango Server
- Zahtjevi agentima uvijek dobiju odgovor: neuspjelo pokretanje, rušenje tijekom zahtjeva ili izgubljena veza završavaju zahtjeve na čekanju s jasnim razlogom, posao preuzima novi proces i nijedna se naredba ne izvršava dvaput; red čekanja ograničene je veličine i uvijek ostavlja mjesta za zaustavljanje sesije.

## iPhone
- Nit se smatra aktivnom dok rade njezini agenti u pozadini, i nakon što je njezin vlastiti odgovor završio.
- CI pokretanja i poslovi koji su preskočeni, otkazani ili završeni bez rezultata prikazuju se kao takvi sivo umjesto kao uspješni, a preskočeni posao kaže da nema zapisnik umjesto da tvrdi da repozitorij ne postoji.
- Skice Software Factoryja mogu se na iPhoneu prikazati, urediti, pokrenuti i odbaciti; otvorena kartica skice preuzima izmjene s iPhonea, a iPhone se povezuje s ponovno pokrenutim poslužiteljem umjesto sa zastarjelim.
