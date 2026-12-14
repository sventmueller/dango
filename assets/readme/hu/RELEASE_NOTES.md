## Szerkesztő
- A fájl mentése közben begépelt szöveg összeomlás után már nem veszhet el: a helyreállítási másolat csak akkor törlődik, amikor a dokumentum ténylegesen el van mentve, és egy régebbi másolási feladat sem egy újabb másolatot nem törölhet, sem egy törölt másolatot nem hozhat vissza.
- A mentés mindig véget ér: ha a lemez foglalt vagy nem érhető el, a Dango korlátozott ideig újrapróbálkozik lefagyás nélkül, majd közli az okát, és a nem mentett módosításokat a szerkesztőben tartja ahelyett, hogy elakadna vagy sikert jelentene.
- A fájlok megnyitása és mentése elsőbbséget élvez az előnézetekkel és a háttérben végzett karbantartással szemben, így egy lassú Markdown-előnézet vagy egy leterhelt mappa már nem tartja fel a ⌘S-t; a beállítások és az ablakelrendezések foglalt lemez esetén már nem a fő szálon íródnak.
- Az Ugrás a definícióra, a Használatok keresése és a szimbólumlista a fő szálon kívül készíti elő az eredményeit, minden sort közvetlenül keres ki a fájl újraolvasása helyett, és figyelmen kívül hagyja azokat a válaszokat, amelyek azután érkeznek, hogy gépelt vagy lapot váltott.
- Az előrejelzés javaslatának elfogadásakor csak a dokumentum módosult része cserélődik, és a titkos adatok ellenőrzése, mielőtt szöveg megy egy külső szolgáltatóhoz, most pontosan az elküldött szövegre vonatkozik, akkor is, ha egy fájlt más tartalommal nyitnak meg újra.

## Ügynökök
- A fájlok üzenethez csatolása már nem a fő szálon olvassa be őket; a nagy fájlokat és a sorrészleteket csak a szükséges mértékig olvassa, a mellékletek pedig megtartják a sorrendjüket, akármennyi ideig tart is az egyes elemek beolvasása.
- Az API-kulcsokat a kulcskarikából olvassa ki a használatuk pillanatában ahelyett, hogy a teljes munkamenet alatt a memóriában tartaná őket, utána törli őket a memóriából, és kihagyja őket a diagnosztikai kimenetből.
- A Dango nyomon követi, mennyi memóriát foglalnak a termináljai, szerkesztői, ügynök-idővonalai és képei, és memóriahiány esetén felszabadítja azoknak a lapoknak az adatait, amelyek egy ideje nem látszottak, az előzmények, a visszagörgetési puffer, a kijelölések és a nem mentett szöveg érintése nélkül.

## Biztonság
- A projekt iránti bizalom most azt a mappát követi, amelyre egy hivatkozás mutat: egy másik mappába áthelyezett hivatkozást újra ellenőriz, egy olvashatatlan bizalmi fájl pedig felülírás helyett letiltja a módosításokat.

## Dango Server
- Az ügynököknek szóló kérések mindig választ kapnak: egy sikertelen indítás, egy kérés közbeni összeomlás vagy egy megszakadt kapcsolat egyértelmű indoklással lezárja a várakozó kéréseket, egy új folyamat veszi át a munkát, és egyetlen parancs sem fut le kétszer; a sor mérete korlátozott, és mindig marad benne hely egy munkamenet leállításához.

## iPhone
- Egy szál addig számít dolgozónak, amíg a háttérben futó ügynökei futnak, akkor is, ha a saját válasza már véget ért.
- A kihagyott, megszakított vagy eredmény nélkül véget ért CI-futások és jobok ennek megfelelően szürkén jelennek meg, nem sikeresként, és egy kihagyott job közli, hogy nincs naplója, ahelyett hogy azt állítaná, hogy a tároló nem létezik.
- A Software Factory piszkozatai megjeleníthetők, szerkeszthetők, elindíthatók és elvethetők az iPhone-on; egy megnyitott piszkozatlap átveszi az iPhone-on végzett módosításokat, és az iPhone az újraindított szerverhez csatlakozik az elavult helyett.
