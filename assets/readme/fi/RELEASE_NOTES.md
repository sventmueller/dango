## Asetukset
- Asetusikkuna on rakennettu kuten macOS:n oma: sivut sivupalkissa symboleineen, sivun nimi ikkunan otsikkona ja jokainen sivu pyöristetyistä laatikoista koostuvina osioina, rivin otsikko vasemmalla, sen kytkin tai säädin oikealla ja selitys harmaalla alla. ”Yleiset”-sivu jakautuu ryhmiin: ikkunat, fonttikoot, editori, selain ja synkronointi.

## Työtilat ja Git
- Gitillä on oma symboli toimintopalkissa, kahden haaran yhdistäminen, ja muutosten määrä sen kulmassa.
- Työtilojen luettelo on rauhallisempi: jokainen rivi näyttää nimen valitsemasi kansion ja sinua odottavien asioiden yläpuolella, ilman kansiosymbolia.

## Agentit
- Codexin luvat pysyvät sinulla: ellei toisin määrätä, Codex 0.175 antaa joidenkin OpenAI-istuntojen luvat omalle katselmoija-agentilleen, joten Dango pyytää nyt aina, että ne tulevat sinulle.
- Claude-ketjua voi taas jatkaa toisella tilillä Claude Code 2.1.341:n kanssa, joka muuten kieltäytyy jatkamasta istuntoa, jonka toinen tili aloitti.
- Tilivalikko näyttää taas ensimmäisen otsikkonsa, ja tilit ovat ilman agentin kipinää; otsikot ryhmittelevät ne.

## Korjattu
- Työtilan vaihto saattoi jättää ikkunan tilaan, jossa se ei enää piirtynyt ja hylkäsi jokaisen hälytyksen, myös lopetuksen vahvistuksen, kun AppKit aiheutti virheen välilehtiä uudelleenryhmiteltäessä. Vaihto viedään nyt aina loppuun, ja ikkuna saa välilehtensä takaisin.
- Kaikki riippuvuudet on päivitetty uusimpaan versioonsa.
