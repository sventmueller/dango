## Pääte
- Ikkunan koon muuttaminen, kun pääte on vieritetty taaksepäin historiassaan, ei enää kaada Dangoa.
- Ohjelma, joka lähettää leikepöydälle yli 64 kt, ei enää jätä sinne katkaistua osaa; Dango ohittaa koko pyynnön.
- Korjattu harvinainen tapaus, jossa pääte näytti vierityksen tai koon muuttamisen jälkeen hetken vanhemman näkymän.

## AI-välilehti
- Kirjautuminen Codexiin tai Codexin kautta MCP-palvelimeen kertoo nyt, onnistuiko se, ja avoin valintaikkuna näyttää uuden tilan.

## Git
- Dango lukee repositorion `.git`-tiedoston täsmälleen kuten Git, enintään 1 MiB ja ei koskaan linkin kautta, joten valmisteltu repositorio ei voi enää saada Dangoa lukemaan gigatavuja tai tiedostoa, johon linkki osoittaa.
