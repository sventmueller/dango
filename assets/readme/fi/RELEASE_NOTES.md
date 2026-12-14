## Editori
- Tiedoston tallennuksen aikana kirjoittamasi teksti ei enää voi kadota kaatumisen jälkeen: palautuskopio poistetaan vasta, kun dokumentti on todella tallennettu, eikä vanhempi kopiointityö voi poistaa uudempaa kopiota eikä tuoda poistettua takaisin.
- Tallennus päättyy aina: kun levy on varattu tai ei käytettävissä, Dango yrittää uudelleen rajatun ajan jäätymättä, kertoo sitten syyn ja säilyttää tallentamattomat muutoksesi editorissa sen sijaan, että jumittuisi tai ilmoittaisi onnistumisesta.
- Tiedostojen avaaminen ja tallentaminen menevät esikatselujen ja taustalla tehtävän ylläpidon edelle, joten hidas Markdown-esikatselu tai kiireinen kansio ei enää viivytä ⌘S:ää; asetuksia ja ikkunoiden asetteluja ei enää kirjoiteta pääsäikeessä, kun levy on varattu.
- Siirry määrittelyyn, Etsi käyttökohdat ja symboliluettelo valmistelevat tuloksensa pääsäikeen ulkopuolella, hakevat jokaisen rivin suoraan sen sijaan, että lukisivat tiedoston uudelleen, ja ohittavat vastaukset, jotka saapuvat sen jälkeen, kun olet kirjoittanut tai vaihtanut välilehteä.
- Kun hyväksyt ennustuksen ehdotuksen, vain dokumentin muuttunut osa korvataan, ja salaisuuksien tarkistus ennen tekstin lähettämistä ulkoiselle palveluntarjoajalle koskee nyt täsmälleen lähetettävää tekstiä, myös kun tiedosto avataan uudelleen eri sisällöllä.

## Agentit
- Tiedostojen liittäminen viestiin ei enää lue niitä pääsäikeessä; suuria tiedostoja ja riviotteita luetaan vain niin pitkälle kuin tarvitaan, ja liitteet pysyvät järjestyksessään riippumatta siitä, kuinka kauan kukin vie.
- API-avaimet luetaan Avainnipusta silloin, kun niitä käytetään, sen sijaan että ne pidettäisiin muistissa koko istunnon ajan, poistetaan sen jälkeen muistista ja jätetään pois diagnostiikkatulosteista.
- Dango seuraa, kuinka paljon muistia sen päätteet, editorit, agenttien aikajanat ja kuvat vievät, ja vapauttaa muistin käydessä vähiin niiden välilehtien tietoja, jotka ovat olleet jonkin aikaa piilossa, koskematta historiaan, vierityshistoriaan, valintoihin tai tallentamattomaan tekstiin.

## Suojaus
- Projektin luottamus seuraa nyt kansiota, johon linkki osoittaa: toiseen kansioon siirretty linkki tarkistetaan uudelleen, ja lukukelvoton luottamustiedosto estää muutokset sen sijaan, että se kirjoitettaisiin yli.

## Dango Server
- Agenteille lähetetyt pyynnöt saavat aina vastauksen: epäonnistunut käynnistys, kaatuminen pyynnön aikana tai katkennut yhteys päättää odottavat pyynnöt selkeällä syyllä, uusi prosessi ottaa työn hoitaakseen eikä mitään komentoa ajeta kahdesti; jonon koko on rajattu, ja siinä on aina tilaa istunnon pysäyttämiselle.

## iPhone
- Ketju lasketaan työskenteleväksi niin kauan kuin sen taustalla toimivat agentit ovat käynnissä, myös sen oman vastauksen päätyttyä.
- Ohitetut, perutut tai ilman tulosta päättyneet CI-ajot ja -työt näytetään sellaisina harmaalla eikä onnistuneina, ja ohitettu työ kertoo, ettei sillä ole lokia, sen sijaan että väittäisi, ettei repositoriota ole olemassa.
- Software Factoryn luonnoksia voi näyttää, muokata, käynnistää ja hylätä iPhonessa; avoin luonnosvälilehti ottaa iPhonessa tehdyt muutokset vastaan, ja iPhone yhdistää uudelleen käynnistettyyn palvelimeen vanhentuneen sijaan.
