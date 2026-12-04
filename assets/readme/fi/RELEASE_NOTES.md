## Software Factory
- ”Uusi työtilaus…” avaa luonnosvälilehden pienen arkin sijaan. Kuvaat tavoitteen samassa kirjoituskentässä kuin AI-välilehdellä, Markdownilla, ja voit vetää tai liittää siihen tiedostoja, kuvia ja tekstiä; sovellus säilyttää niistä kopiot työtilauksen mukana ja tarkistaa tekstiliitteet salaisuuksien varalta ennen aloitusta.
- Valitse kulku itse: ”Suunnittelun kautta” antaa suunnittelijan kirjoittaa ensin määrittelyn, ”Suoraan” aloittaa rakentamisen heti.
- Suunnittelun kautta suunnittelija voi esittää sinulle kysymyksiä, joihin vastaat välilehdellä, tai jakaa suuren tavoitteen kahdesta kahdeksaan osatilaukseen. Voit yhdistää, pudottaa tai kommentoida niitä ennen kuin ne luodaan; osatilaus, joka riippuu toisesta, odottaa, kunnes se on otettu käyttöön, ja aloittaa sitten uudesta tilasta.
- Työtilauksen välilehti näyttää, mitä juuri nyt tapahtuu: vuoron, ajan, kustannukset ja viimeisimmät työkalukutsut. Rakentajan kysymykset näkyvät tekstinsä ja vastauskentän kanssa, lupapyynnöt näyttävät komennon sekä ”Salli” ja ”Hylkää”.
- Katselmoit diffin suoraan välilehdellä: hyväksy tai hylkää kukin lohko, merkitse tiedostoja katsotuiksi ja näe katselmoijan havainnot lohkonsa vieressä.
- Testiraportissa on kaksi tasoa: ensin kriteerit, läpäistyt tarkistukset ja kustannukset, kaikki muu kohdassa ”Lisätiedot”.
- Projekti, jolla ei ole vahvistettuja tarkistuskomentoja, alkaa asennuksella, joka tunnistaa ne, antaa sinun valita, mitä kopioidaan mukana, ja tekee koeajon omassa worktreessään; vain vihreä koeajo vahvistaa asennuksen.
- Selkeämmät nimet: ”Testiraportti”, ”Tarkistukset”, ”Sallitut polut” ja ”Avustaja”. Tyhjä yleisnäkymä selittää työtilauksen neljä vaihetta.

## AI-välilehti
- Claude-välilehdillä yli 10 sekuntia kestävä aliagentti tai komentotulkin komento siirtyy taustalle, joten keskustelu jatkuu sen työskennellessä.
- Linkki taustalla tehtävään työhön näkyy vain Claude-välilehdillä, ainoilla, joilla se tekee jotain.
- Codex-komento, jonka hiekkalaatikko estää, näkyy nyt omana komentokorttinaan, myös kun Codex suoritti sen skriptistä.
- Claude-tilauksella tyhjennetty keskustelu ei enää näytä kustannuksia dollareina.

## Työtilat
- Työtilan tervetulovälilehti on projektin aloitussivu: sen nimi, polku, haara, muuttuneet tiedostot ja CI:n tila, ”Aloitus”, jossa on uusi AI-ketju, pääte, Avaa nopeasti ja työtilaus, sekä ”Jatka”, jossa ovat kansion viimeisimmät agenttiistunnot.
- Ikkuna näkyy käynnistyksessä puolen sekunnin kuluttua myös monen työtilan kanssa: näytön ulkopuoliset työtilat palaavat heti sen jälkeen.
- Valinta työtilaluettelossa pysyy harmaana, kun luettelolla on näppäimistön kohdistus.

## Editori
- rust-analyzerin upotetut vihjeet näkyvät heti, kun se on ladannut projektin, ilman että ensin tarvitsee vierittää tai kirjoittaa.
