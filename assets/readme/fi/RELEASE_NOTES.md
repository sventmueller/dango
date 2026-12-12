## Linux-palvelin
- Linux-palvelin tarjoaa nyt iPhonelle kaiken saman kuin Mac, myös silloin kun Macisi on sammutettu: Gitin tilan, diffit, commitin ja pushin, tiedostojen selaamisen, esikatselun, luomisen ja tallentamisen, CI-ajot lokeineen, uudelleenkäynnistyksen ja korjauksen, jokaisen palvelimelle asennetun agentin kolmen kiinteän sijaan sekä Software Factoryn.
- iPhone ilmoittaa sinulle, kun Linux-palvelimen agentti on valmis, työtilaus odottaa sinua tai pipeline on epäonnistunut, ja kysyy sinulta siellä agentin lupia.
- Git, CI ja Software Factory käyttävät Linux-palvelimella palvelimen omia tunnistetietoja (gh, glab tai ympäristömuuttujat); Macistasi ei oteta mitään.
- Software Factory suorittaa Linux-palvelimella tarkistuksensa ja agenttien komennot bubblewrap-hiekkalaatikossa. Ilman toimivaa bubblewrapia se pysyy pois päältä, ja iPhone kertoo miksi.
- Linux 6.12:sta alkaen hiekkalaatikko estää myös yhteydet abstrakteihin socketteihin ja signaalit sen ulkopuolisille prosesseille sekä pitää piilossa tunnistetiedostot, jotka luodaan vasta käynnistyksen jälkeen.

## iPhone
- Linux-palvelimen työtilat eivät enää näy kahdesti, kun ne ovat auki Macissasi.
