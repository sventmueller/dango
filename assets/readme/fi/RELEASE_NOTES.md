## Editori
- Shift-Tab vähentää koskemiensa rivien sisennystä yhdellä tasolla, säilyttää kokonaisten rivien valinnan ja on yksi kumoamisvaihe, kuten Tab; valinnan tyhjät rivit pysyvät ennallaan, joten Shift-Tab kumoaa Tabin.
- Enter sisentää lohkon avaavien sanojen jälkeen, ja lohkon sulkevat sanat palaavat sen alun syvyyteen; Pythonissa rivi, joka seuraa sanoja `return`, `pass`, `raise`, `break` tai `continue`, palaa yhden tason taaksepäin.
- CSS, SCSS ja Less väritetään kokonaan: valitsimet, ominaisuudet, arvot, yksiköt ja at-säännöt, kuten `@font-face`. Lua saa värinsä kielipalvelimeltaan, missä mikään lekseri ei väritä sitä.
- Muotoilu kielipalvelimella tai projektin Prettierillä pitää kohdistimen ja valinnan merkeissä, joita se ei muuta, ja säilyttää rivinvaihdon tiedoston lopussa; ”Muotoile dokumentti” ja ”Nimeä uudelleen” tarjotaan vain, missä palvelin tai Prettier osaa ne.
- Tiedosto avautuu kohdistin alussa; Latin-1-tiedosto kertoo, miksi se avautuu vain luku -tilassa; Dangon ulkopuolella muutetun tai poistetun tiedoston palkki pitää painikkeensa oikeassa reunassa.
- Usealla kohdistimella kirjoittaminen kumoutuu samoin kuin yhdellä kirjoittaminen, kaksoisvälilyönti koodissa ei enää muutu pisteeksi, ja ⌥⇧F muotoilee dokumentin sen sijaan, että kirjoittaisi ”Ï”.
- Blame rivin lopussa näkyy heti, kun kohdistin tulee riville, eikä vasta rivin muokkauksen jälkeen, ja rajoitetussa tilassa syntaksivärit näkyvät saman tien.
- Markdown-esikatselu näyttää koko dokumentin ”Siirry määrittelyyn” -komennon jälkeen eikä vain sen otsikkoa.

## Kielipalvelimet
- Hover-tekstit näyttävät koodin, otsikot, korostukset ja HTML-merkit sellaisinaan, ilman takahipsuja, tähtiä tai `&lt;`-merkintöjä; napsautus avoimen hoverin alla olevaan sanaan sijoittaa kohdistimen, ja hover katoaa, kun kumoaminen muuttaa sen tekstiä.
- Virheilmoitus näkyy, kun osoitin pysähtyy ongelman kohdalle, eikä vasta, kun hyppäät siihen.
- Allekirjoitusapu avautuu, kun täydennys jättää kohdistimen kutsun sisään, seuraa kohdistinta, kun sen edellä oleva upotettu vihje muuttaa leveyttään, näyttää dokumentaationsa muotoiltuna tekstinä, pysyy perässä, kun kirjoitat nopeammin kuin palvelin vastaa, ja toimii Javassa.
- Täydennysluettelot sulkeutuvat, kun kohdistin siirtyy muualle, ja tiedosto, jolla on kaksi palvelinta, kuten CSS ja Emmet, näyttää toisen palvelimen kohdat, kun ensimmäisellä ei ole yhtään. Luan täydennykset lisäävät sulkeensa ja paikkamerkkinsä, ja Lua näyttää upotetut vihjeet.
- Pikakorjauksista jäävät pois refaktoroinnit, jotka palvelin poistaa käytöstä; CSS-palvelimen korjaukset toimivat; nimeäminen uudelleen gopls:llä ja clangd:llä ulottuu tiedostoihin, joita mikään editori ei ole avannut, myös toisella kerralla.
- ”Avaa nopeasti” löytää symbolit `#`-merkillä editorin palvelimen ollessa käynnissä, siirtyy kohtaan `file:line`, löytää tiedostot, joita Git seuraa, vaikka ohitussääntö kattaa ne, ja avaa valitun symbolin nimi valittuna; ”Takaisin” sen jälkeen, kun ”Siirry määrittelyyn” on avannut uuden tiedoston, ottaa yhden askeleen.
- Tilarivi tarjoaa asennettavaksi HTML:n ja CSS:n puuttuvan pääpalvelimen eikä toista palvelinta.

## Ajo, testaus ja virheenjäljitys
- Testien tuloste go testistä ja nextestistä näkyy tekstinä, ja ”Testiajon tuloste” avautuu alusta; käyttäjän pysäyttämää testiä ei enää lasketa epäonnistuneeksi.
- ”Etsi testit” luettelee testit nextestillä; kansio, jossa ei ole testityökalua tai jonka työkalu ei osaa luetella testejä (Python ilman pytestiä), kertoo syyn tyhjän paneelin sijaan; pelkän luettelemisen jälkeen paneelissa lukee ”Testejä ei ole vielä ajettu”.
- ”Testin virheenjäljitys” kääntää testin oman paketin Rust-testiohjelman ja pysäyttää epäonnistuvan Python-testin kerran eikä uudelleen pytestin lopetuksessa.
- Virheenjäljitin pysähtyy Rustin panic-tilanteeseen nykyisillä työkaluketjuilla, näyttää Go-ohjelmien tulosteen, pitää sovittimen viestit erillään ohjelman tulosteesta ja pysyy reagoivana myös 200 000 tulosterivin kanssa.
- Kaksi samannimistä muuttujaa näkyvät kumpikin omalla rivillään; puuttuva virheenjäljityssovitin mainitsee kielen; muutettu `launch.json` näkyy valikossa heti, ja valittu määritys näkyy valikossaan.
- Testikuvake marginaalissa ei enää leikkaudu, ja sen napsauttaminen ajaa testin keskeytyskohdan asettamisen sijaan.

## Agentit
- Agenttipaneelissa lukee ”Ei vielä istuntoja”, ja se tarjoaa tavan aloittaa istunto niin kauan kuin kansiolla ei ole yhtään.
- Taaksepäin kelauksen jälkeen yksittäinen tiedosto ilmoitetaan muodossa ”1 tiedosto palautettu”, keskustelu näkyy kerran kohdassa ”Jatka”, OpenCoden virhe näkyy kerran, ja taaksepäin kelattu Codex- tai OpenCode-välilehti palaa uudelleenkäynnistyksen jälkeen omalla agentillaan.
- Jatkettu Claude-istunto säilyttää kunkin merkinnän oman ajan; uudelleennimetty Claude-istunto ja arkistoitu mutta avoin AI-välilehti palaavat uudelleenkäynnistysten jälkeen; epäonnistunut Clauden käynnistys näyttää virheensä kerran.
- AI-syöttökenttä ottaa editorin nykyisen valinnan välilehden vaihdon jälkeen, eikä OpenCoden virhe enää tarjoa kirjautumista Claudeen.
- Claude-välilehdellä /mcp avaa MCP-näkymän ja pelkkä /config avaa asetukset; agenttien näkymissä pitkät nimet rivittyvät sen sijaan, että ne katkaistaisiin.

## Software Factory
- Työtilauksen vaihepalkki on yhtä leveä kuin sen vaiheet, laskee ”Vastaanotto”-vaiheen saavutetuksi heti, kun työ on otettu vastaan, ja sen ”9 min sitten” jatkaa laskemista silloinkin, kun yhtään työtilausta ei ole käynnissä.
- ”Uusi työtilaus” -lomake mahtuu ikkunaan levittämättä sitä, näyttää harmaalla, mitä vielä puuttuu, kunnes syötät jotakin, ja sen tyhjä ”Tarkistuskomento”-kenttä säilyttää kirjoittamasi.
- Paremmuusjärjestyksen painikkeet ovat käytössä vain siellä, missä ne tekevät jotakin, ja asennuksen vahvistuspainike näyttää ensisijaiselta vasta, kun se tekee jotakin.

## Tiedostot, välilehdet ja ikkunat
- Tiedostot-paneelissa lukee ”Kansiota ei löytynyt”, kun avoin kansio nimetään uudelleen tai poistetaan, ja paneeli luettelee kansion taas, kun se on palannut; kansio ilman lukuoikeutta kertoo sen; kaksoisnapsautus pitää tiedoston omalla välilehdellään.
- Napsautukset välilehtipalkkiin osuvat osoittimen alla olevaan välilehteen myös uudelleenkäynnistyksen jälkeen, kun työtilat on palautettu, tai kun tiedosto avataan taustalla olevaan työtilaan, ja välilehdet säilyttävät kuvakkeensa; taustalla oleva välilehti näyttää tallentamattomat muutokset.
- ”+”-painikkeella avattu uusi välilehti avautuu siihen, missä ikkuna nyt on; ”Yhdistä kaikki ikkunat” yhdistää jokaisen ikkunan sisältöineen; ⌘W sulkee asetukset ja ACP-rekisterin ikkunan.
- Käynnistyksessä palautetut työtilat säilyttävät välilehtiensä järjestyksen ja palauttavat kuva-, PDF- ja piirrosvälilehdet; taustalla olevan työtilan luottamuskysymys odottaa, kunnes työtila tulee etualalle.
- Korvaus projektissa ulottuu tiedostoihin, joiden palautettua välilehteä ei ole vielä näytetty, ja komentopaletti avautuu nykyisessä välilehdessä sivupalkin ja Tarkastus-sarakkeen eteen.

## Pääte ja Git
- Kutistetun lohkon ”⋯ piilotettuja rivejä: 3” laajenee napsautuksella, eikä komentolohkon palkki enää peitä komentoa.
- Hylätyn haaranvaihdon jälkeen Git-paneeli näyttää nykyisen haaran; AI:n kirjoittaman commit-viestin kumoaminen poistaa myös sen merkinnän.

## Asetukset
- Hinnat ja budjetit näytetään desimaalipilkulla, jos alueasetuksesi käyttävät sitä; avoin asetusikkuna näyttää heti muutokset, jotka on tehty toisella Macilla, valikoissa tai sivupalkissa.
- ”Clauden tallennetut säännöt” näyttää ”Koskee”-sarakkeensa kokonaan.

## Appi
- Kun avaat Dangon uudelleen heti lopettamisen jälkeen, se käynnistyy eikä näytä ikkunaa, joka katoaa saman tien; lopettaminen ei enää ilmoita etätyötilan yhteyden päättymisestä, ja tallentamattomien muutosten valintaikkuna mainitsee yksittäisen tiedoston nimeltä ja tarjoaa vaihtoehdon ”Tallenna”.
- Kun olet luottanut kansioon, tilarivi ei enää sano, että ehdotukset toimivat vain luotetuissa kansioissa.
- Etäyhteyden valintaikkuna kertoo, että Git, testit, kontit ja virheenjäljitin toimivat palvelimella, kun sallit sen, ja Kontit-paneeli pitää kontin iän ajan tasalla.
- Englanninkieliset tekstit kirjoittavat ”…” ilman edeltävää välilyöntiä, kuten macOS, ja oikealta vasemmalle kirjoitettavissa kielissä tiedostopuun ja haun nuolet osoittavat oikeaan suuntaan.
- JSON luetaan serde_json 1.0.157:llä, joka korjaa kaksi julkaistua haavoittuvuutta epäluotettavan syötteen jäsentämisessä.
