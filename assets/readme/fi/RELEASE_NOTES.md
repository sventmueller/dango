## iPhone
- Puhelin listaa työtilat Macin sivupalkin järjestyksessä ja näyttää jokaisen käynnissä olevan Dango-kopion omassa osiossaan; suljettu kopio poistuu listalta kolmen minuutin kuluessa.
- Enintään 256 kt:n tekstitiedostoja voi muokata puhelimessa; tallennus päätyy Maciin vain, jos tiedosto ei ole siellä muuttunut eikä mikään editori pidä sitä tallentamattomana. Enintään 20 Mt:n kuvat, PDF:t, ääni, video, fontit ja toimisto-asiakirjat avautuvat esikatseluun.
- Korjaukset puhelintestauksesta: haara seuraa committia tai pushia, Ctrl-C:llä pysäytetty komento ei enää ole epäonnistunut, kysymys ilmoittaa vasta, kun sen vastaukset ovat valmiina, ja työtilojen lista kertoo puuttuvasta iCloud-tilistä tai Macista sen sijaan, että jäisi tyhjäksi.
- Puheohjaus vastaa lyhyemmin: se ei enää toista eikä vahvista sanomaasi ja mainitsee promptista vain ketjun, johon se menee. Se vastaa puhumallasi kielellä, muuten sovelluksen kielellä, ja sanelu litteroidaan sovelluksen kielellä.

## CI
- Työtilan CI-tila Macissa ja puhelimessa laskee vain kunkin työnkulun uusimman ajon, joten vanhempi virhe, jonka myöhempi ajo korjasi, ei enää näy epäonnistuneena.
