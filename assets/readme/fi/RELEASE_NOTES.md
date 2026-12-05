## Editori
- Komentopaletti (⇧⌘P) näyttää jokaisen valikkorivin komennon pikanäppäimineen ja valikkopolkuineen ja suorittaa sen samoin kuin valikko.
- ”Laajenna valintaa” (⌃⇧⌘→) ja ”Supista valintaa” (⌃⇧⌘←) laajentavat valintaa askel kerrallaan ympäröivään koodiin ja supistavat sitä taas. Laskostus, jäsennys, murupolku ja kiinnitetty vieritys toimivat nyt myös ilman kielipalvelinta kielille Rust, Go, TypeScript, JavaScript, Python ja JSON.
- Useilla kohdistimilla kuollutta näppäintä käyttäen kirjoitettu tai pohjassa pidetyn näppäimen valikosta valittu aksentti tulee jokaisen kohdistimen kohdalle, ja yläpuolelle tai alapuolelle lisätty kohdistin osuu sinne, minne nuolinäppäin sen veisi, myös emojien vieressä ja rivitetyillä riveillä.
- Vähintään 20 Mt:n tiedostot sekä tiedostot, joissa on yli 10 000 merkin rivi, kuten minimoidut bundlet, avautuvat vain luku -tilassa ilman värejä, laskostusta ja kielipalvelinta, ja tekstin yläpuolella näkyy ilmoitus.
- Kirjoittaminen hyvin suuriin tiedostoihin on nopeampaa: 10 Mt:n tiedostossa jokainen näppäily näkyy noin 11 ms:ssa.
- TypeScript ja JavaScript näyttävät upotettuja vihjeitä parametrien nimistä ja tyypeistä.
- Go-käännöstagit, jotka on asetettu `goBuildTags`-asetuksena projektin `.dango/settings.json`-tiedostossa, välittyvät gopls:lle, joten käännösehtoja sisältävät tiedostot saavat virheensä ja täydennyksensä.

## Muutokset ulkopuolelta
- Git checkout tai agentti, joka muuttaa monta tiedostoa kerralla, ei enää pysäytä appia.
- Avoimet tiedostot kansioissa, joita tiedostoluettelo ei ole koskaan laajentanut, seuraavat levyllä tehtyä muutosta heti eivätkä vasta, kun Dango tulee etualalle.
- Editori, jossa ei ole tallentamattomia muutoksia, säilyttää kohdistimensa, näytön ylimmän rivin ja kumoushistoriansa, kun agentti kirjoittaa sen tiedoston uudelleen.
- Usean tiedoston kattava uudelleennimeäminen perutaan niissä kaikissa yhdellä ⌘Z:lla, myös tiedostoissa, joita mikään editori ei näytä, kunhan mikään niistä ei ole sen jälkeen muuttunut.

## Työkalupalkki
- Haarapainikkeella on kiinteä leveys, joten haaran vaihtaminen ei enää saa työkalupalkkia nykimään; pitkät haaranimet lyhennetään.
