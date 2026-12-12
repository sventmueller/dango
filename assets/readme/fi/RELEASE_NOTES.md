## Dango Server
- Päätteet, agenttien istunnot, Software Factory ja iPhone-yhteys toimivat nyt Dango Serverissä, taustalla toimivassa apissa, jolla on oma kuvake valikkorivillä. Dangon sulkeminen ei enää lopeta niitä: kun avaat Dangon uudelleen, samat päätteet ja ketjut jatkuvat. Lopetat palvelimen sen valikkorivin kuvakkeesta, ja se kysyy ensin, jos agentteja, päätteitä, joissa on agentteja, tai työtilauksia on käynnissä.
- Uusi asetussivu ”Palvelin” näyttää, mistä lähtien palvelin on ollut käynnissä, sen version sekä yhdistetyt Macit ja iPhonet, ja tarjoaa käynnistyksen sisäänkirjautuessa, uudelleenkäynnistyksen, lopetuksen ja lokin.
- Muut laitteet yhdistävät suoraan verkon yli, esimerkiksi Tailscalen tai ssh-tunnelin kautta, kun olet kerran muodostanut niiden kanssa parin kuusinumeroisella koodilla; jokainen yhteys on salattu, ja jokaisen pariliitetyn laitteen voi poistaa.
- Päätteen ohjelmat toimivat nyt ”Dango Serverin” alla, joten macOS kysyy uudelleen oikeuksia, jotka olet antanut Dangolle.

## Etätyötilat
- Palvelimella, jolle on asennettu Dangon palvelin, päätteet ja agentit toimivat itse palvelimella: ne jatkavat, kun yhteys katkeaa, ja ovat taas paikalla, kun yhdistät uudelleen. Dango yhdistää suoraan verkon yli, kun se onnistuu, ja muuten ssh:n kautta.
- Linux-palvelin näkyy iPhonella iCloudin kautta silloinkin, kun Macisi on sammutettu; Mac muodostaa sen kanssa parin itse, kun se seuraavan kerran yhdistää.

## iPhone
- Agentit ja päätteet pysyvät näkyvissä ja niihin voi vastata, vaikka Dango on suljettu Macilla, ja ”Uusi AI-ketju” käynnistää istunnon palvelimella.

## Mac
- Asetusikkuna kasvaa ja pienenee käyttöliittymän tekstikoon mukana, ja sen rivin nimi on nyt ”Käyttöliittymä”.
- Päivitykset lataavat vain sen, mikä on muuttunut jostakin kolmesta viimeisimmästä versiosta, ja levykuva on pienempi.
