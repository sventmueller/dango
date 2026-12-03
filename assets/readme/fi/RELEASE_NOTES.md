## Etätyötilat
- ”Etätietokone…” Työtilat-paneelin ”+”-valikossa avaa työtilan toisella koneella SSH:n kautta kansioidesi rinnalle. Päätteet ja AI-agentit toimivat siellä; sen rivi näyttää tilin, kansion ja yhteyden, ja sen kontekstivalikossa ovat ”Yhdistä uudelleen”, ”Irrota” ja ”Muokkaa yhteyttä…”. Uudelleenkäynnistyksen jälkeen se yhdistää taas.
- Tiedostoluettelo, haku, ”Avaa nopeasti” ja esikatselu toimivat tiedostojen vain luku -kopiolla, joka seuraa palvelinta. Tallentaminen, luominen, nimeäminen uudelleen ja poistaminen tapahtuvat palvelimella.
- Git toimii palvelimella: tila, valmistelu, commit, hylkääminen, stash ja push, ja muutosmerkit näkyvät editorissa.
- Kielipalvelimet toimivat tällä Macilla kopion päällä käynnistämättä mitään, mitä projekti määrittää. Testit, Prettier, Docker, edelleenohjatut portit, CI ja tarkistuspisteet toimivat palvelimella, kun olet valinnut ”Suorita palvelimella”.
- Virheenjäljitin käynnistää sovittimensa palvelimella Go:lle, Node.js:lle, Pythonille ja Rustille (Rust tarvitsee siellä LLDB:n); keskeytyskohdat asetetaan kopion tiedostoihin, ja suoritus pysähtyy niihin.

## Työtilat
- Työtilan piste Työtilat-paneelissa seuraa sen agentteja heti.
