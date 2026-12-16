## Työtilat palvelimilla
- Jokainen työtila on nyt täsmälleen yhdellä palvelimella, Macisi omalla tai Linux-isännällä, ja jokainen asiakas näyttää kyseisen palvelimen luettelon: yhdistä Mac-sovellus tai iPhone-sovellus palvelimeen, niin sen työtilat ovat siellä ilman, että lisäät niitä uudelleen.
- Sekä Mac-sovellus että iPhone-sovellus luovat ja poistavat työtiloja palvelimella. Poistaminen ei koskaan poista työtilan kansiota; jos siinä on vielä käynnissä päätteitä tai agentteja, Dango nimeää ne ja kysyy ennen kuin pysäyttää ne.
- Palvelimen lisääminen ja työtilan luominen ovat nyt erilliset vaiheet, joten palvelin voi aloittaa tyhjänä. iPhonessa uusi työtila valitsee kansion palvelimen kotikansiosta, voi luoda uuden ja pyytää Face ID:tä tai koodiasi ennen kuin luottaa siihen.
- Linuxissa `ide-server workspace list|add|remove|rename|trust` tekee saman komentoriviltä.
- Olemassa olevat työtilat, luotetut kansiot ja ikkunoiden asettelut siirtyvät mukaan ensimmäisellä käynnistyskerralla.
- Sivupalkissa etätyötila näyttää osoitteensa muodossa `ssh://account:folder` yhteyskytkimen sijaan, oranssina yhteyden ollessa katki ja punaisena yhteyden epäonnistuttua; Yhdistä uudelleen, Katkaise yhteys ja Muokkaa yhteyttä ovat sen pikavalikossa.

## iPhone
- PDF:t, kuvat, Office-dokumentit ja muut tiedostot, joita iPhone esikatselee, avautuvat taas työtiloissa, jotka ovat palvelimella, jonka iPhone tavoittaa suoraan; aiemmin ne tulivat vain iCloudin kautta, jota Linux-palvelin ei käytä.

## Agentit
- Dangon oman agentin jokaisen vuoron jälkeen AI-välilehti näyttää ”N tiedostoa muutettu · Katselmoi”: säilytä tai hylkää kukin muutos, peru hylkäys ja muokkaa osaa paikallaan kaksoisosoittamalla.
- Dangon agentti ei voi enää kirjoittaa kansioon `.git` eikä lukea tallennettuja kirjautumistietoja, ei edes kaikilla myönnetyillä luvilla, ja se kieltäytyy komennoista, jotka poistaisivat kotikansiosi, projektin tai levyn.
- Dangon agentin shell-komento voi pyytää verkkoyhteyttä tai ylimääräisiä kirjoitettavia kansioita juuri sille yhdelle komennolle; sallit sen kerran, ketjulle tai et lainkaan.
- Dangon agentti muokkaa luotettavammin: useita korvauksia yhdessä vaiheessa, sisennyksen joustava vertailu ja selkeä virhe, kun tiedosto on muuttunut sen lukemisen jälkeen. Se myös löytää määrittelyt ja viittaukset, nimeää symboleja uudelleen ja käyttää kooditoimintoja kielipalvelimien kautta.
- Tarkistettu versioilla Claude Code 2.1.348 ja Codex 0.178.0.

## Editori
- Reunus näyttää valmistellut ja valmistelemattomat muutokset kahdella sävyllä, ja sen ponnahdusikkuna valmistelee muutoksen, peruu valmistelun tai palauttaa sen.
- Uusi ”Ongelmat”-paneeli kerää kielipalvelimien diagnostiikan ja päätteen tulosteesta löytyneet virheet tiedostoittain, suodatettavina vakavuuden ja lähteen mukaan.
- Kohdistimen alla olevan symbolin esiintymät korostetaan, lukemiset ja kirjoitukset kahdella sävyllä, ja määrittelyjen yläpuolelle ilmestyy Code Lens -tietoja.
- Tiedoston uudelleennimeäminen tiedostopuussa päivittää siihen viittaavat tuonnit, jos kielipalvelin tukee sitä.
- Kopioi linkki nykyiselle riville tai commitiin palveluissa GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps ja sourcehut.
- Vim-tila tuntee funktiot, luokat, kommentit ja sisennyksen tekstiobjekteina.
- Omat tehtävät muuttujineen tiedostosta `tasks.json` projektissa tai kaikille projekteille, toiminnoilla ”Suorita tehtävä…” ja ”Suorita viimeisin tehtävä uudelleen”; `.vscode/tasks.json` voidaan tuoda.
- Virheenjäljitin muuttaa muuttujia ohjelman ollessa pysäytettynä ja täydentää syötettä konsolissaan, jos sovitin tukee sitä.

## Git
- Push, pull ja fetch kysyvät salasanaa tai tunnuslausetta arkissa, kun Git tarvitsee sellaisen, ja voivat säilyttää HTTPS-salasanan Avainnipussa.
- Kun alle 500 tiedostoa on muuttunut, Git lukee vain niiden tiedostojen tilan, mikä pitää suuret repositoriot nopeina.

## Projektit
- Luotetuissa kansioissa Dango lataa `direnv`:n (`.envrc`) ja `mise`:n (`mise.toml`) ympäristön päätteille, tehtäville ja kielipalvelimille.
- Kun sopivaa Nodea ei ole asennettu, Dango tarjoutuu lataamaan varmennetun LTS-version JavaScriptin ja TypeScriptin kielipalvelimille ja virheenjäljittimelle.

## Luotettavuus
- Dango huomaa, kun se jumittuu tai päättyi odottamatta, kirjaa sen lokiinsa ja tarjoaa raporttia seuraavalla käynnistyskerralla; kaikki pysyy Macillasi.
- Lopettaminen ei enää jää odottamaan virheilmoituksen taakse, joka koskee työtilaa ja ilmestyy Dangon lopettaessa.
- Kun usean tiedoston uudelleennimeäminen kumotaan heti sen jälkeen, myös avaamattomat tiedostot palautetaan.
- Pääte ei enää lakkaa piirtämästä, kun useat ikkunat kysyvät fonttiaan samalla hetkellä.
- Omien näppäinoikoteidesi uudelleennimetyt komennot siirtyvät mukaan automaattisesti.
- Kun tiedosto on avattu kaksoisosoittamalla tiedostopuussa, seuraava osoitus ei enää katoa: PDF-tiedostojen, Word-dokumenttien ja arkistojen välilehdet sulkeutuvat taas ensimmäisellä osoituksella sulkemispainikkeeseen.
