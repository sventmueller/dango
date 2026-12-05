## Uređivač
- Paleta naredbi (⇧⌘P) prikazuje svaku naredbu iz trake s izbornicima s njezinim prečacem i putanjom u izborniku te je izvršava kao i izbornik.
- „Proširi odabir” (⌃⇧⌘→) i „Suzi odabir” (⌃⇧⌘←) korak po korak proširuju odabir na okolni kôd i ponovno ga sužavaju. Sažimanje blokova, struktura, navigacijski put i fiksno pomicanje sada rade i bez jezičnog poslužitelja za Rust, Go, TypeScript, JavaScript, Python i JSON.
- S više kursora naglasak upisan mrtvom tipkom ili odabran iz izbornika zadržane tipke umeće se kod svakog kursora, a kursor dodan iznad ili ispod dolazi onamo kamo bi ga odvela tipka sa strelicom, i pokraj emojija i u prelomljenim recima.
- Datoteke od 20 MB i veće te datoteke s retkom duljim od 10.000 znakova, poput minificiranih bundlea, otvaraju se samo za čitanje, bez boja, sažimanja blokova i jezičnog poslužitelja, s obavijesti iznad teksta.
- Tipkanje u vrlo velikim datotekama je brže: u datoteci od 10 MB svaka se tipka prikaže unutar otprilike 11 ms.
- TypeScript i JavaScript prikazuju umetnute savjete za nazive i tipove parametara.
- Go build oznake postavljene kao `goBuildTags` u datoteci `.dango/settings.json` projekta stižu do gopls-a, pa datoteke s ograničenjima izgradnje dobivaju svoje pogreške i dovršavanja.

## Promjene izvana
- Git checkout ili agent koji odjednom mijenja mnogo datoteka više ne zadržava aplikaciju.
- Otvorene datoteke u mapama koje popis datoteka nikad nije proširio odmah prate promjenu na disku, a ne tek kad Dango dođe u prvi plan.
- Uređivač bez nespremljenih promjena zadržava kursor, redak na vrhu zaslona i povijest poništavanja kad agent ponovno napiše njegovu datoteku.
- Preimenovanje u više datoteka poništava se u svima jednim ⌘Z, i u datotekama koje ne prikazuje nijedan uređivač, sve dok se nijedna od njih u međuvremenu nije promijenila.

## Alatna traka
- Gumb grane ima fiksnu širinu, pa promjena grane više ne uzrokuje trzanje alatne trake; dugi nazivi grana se skraćuju.
