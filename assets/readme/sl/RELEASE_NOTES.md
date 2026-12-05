## Urejevalnik
- Paleta ukazov (⇧⌘P) prikaže vsak ukaz menijske vrstice z bližnjico in potjo v meniju ter ga izvede tako kot meni.
- »Razširi izbor« (⌃⇧⌘→) in »Skrči izbor« (⌃⇧⌘←) korak za korakom razširita izbor na okoliško kodo in ga znova skrčita. Zlaganje, oris, drobtinice in pripeto drsenje zdaj delujejo tudi brez jezikovnega strežnika za Rust, Go, TypeScript, JavaScript, Python in JSON.
- Pri več kazalcih se naglas, vtipkan z mrtvo tipko ali izbran v meniju pridržane tipke, vstavi pri vsakem kazalcu, kazalec, dodan zgoraj ali spodaj, pa pristane tam, kamor bi ga odnesla puščična tipka, tudi ob emojijih in v prelomljenih vrsticah.
- Datoteke velikosti 20 MB in več ter datoteke z vrstico, daljšo od 10.000 znakov, na primer minificirani bundli, se odprejo samo za branje, brez barv, zlaganja in jezikovnega strežnika, z obvestilom nad besedilom.
- Tipkanje v zelo velikih datotekah je hitrejše: v datoteki velikosti 10 MB se vsaka tipka prikaže v približno 11 ms.
- TypeScript in JavaScript prikazujeta vdelane namige za imena in tipe parametrov.
- Oznake gradnje Go, nastavljene kot `goBuildTags` v datoteki `.dango/settings.json` projekta, dosežejo gopls, tako da datoteke z omejitvami gradnje dobijo svoje napake in dopolnitve.

## Spremembe od zunaj
- Git checkout ali agent, ki hkrati spremeni veliko datotek, ne zadržuje več aplikacije.
- Odprte datoteke v mapah, ki jih seznam datotek ni nikoli razširil, takoj sledijo spremembi na disku, ne šele ko Dango pride v ospredje.
- Urejevalnik brez neshranjenih sprememb ohrani kazalec, vrstico na vrhu zaslona in zgodovino razveljavitev, ko agent na novo zapiše njegovo datoteko.
- Preimenovanje v več datotekah se z enim ⌘Z razveljavi v vseh, tudi v datotekah, ki jih ne prikazuje noben urejevalnik, dokler se nobena od njih medtem ni spremenila.

## Orodna vrstica
- Gumb veje ima stalno širino, zato preklop veje orodne vrstice ne zatika več; dolga imena vej se skrajšajo.
