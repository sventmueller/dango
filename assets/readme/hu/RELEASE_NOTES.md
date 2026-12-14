## Szerkesztő
- A Prettier csak akkor módosítja a szöveget, ha az egész fájlt beolvasta és teljes választ adott; különben a szöveg változatlan marad, és a Dango megmondja, miért. A formázás a háttérben készül el, és egyetlen visszavonható lépésként kerül alkalmazásra, a közben begépelt szöveget pedig soha nem írja felül.
- Egy nagy fájl formázása és egy több fájlra kiterjedő átnevezés visszavonása sokkal kevesebb memóriát foglal: egy 6 MB-os fájl formázása a csúcson nagyjából egyharmadával kevesebbet igényel.
- A diagnosztika, a szemantikus színek és a vázlat lépést tart a gépeléssel egy nagy fájl elején, anélkül hogy minden jelölést egyenként áthelyezne.
- A Csere a projektben és a nyelvi szerverek több fájlra kiterjedő módosításai a fő szálon kívül keresik meg a fájljaikat, és alkalmazás előtt újra ellenőrzik, hogy minden fájl változatlan-e és a mappája még mindig megbízható-e, így tovább gépelhet, a nem mentett módosítások pedig megmaradnak.

## Ügynökök és terminálok
- Miközben egy ügynök streamel, egy terminál kimenetet ír, és diagnosztika érkezik, a gépelés és a kattintások élveznek elsőbbséget; a háttérben futó frissítések legfeljebb néhány képkockát várnak, és közben haladnak tovább.
- A bezárt szerkesztők, AI-lapok és terminálok azonnal felszabadítják a memóriájukat, az ügynökök idővonalai és a terminál másolási módja pedig már nem tartanak második másolatot abból, amit megjelenítenek.

## Docker, Git és Prettier
- A csonkolt vagy a korlátjánál nagyobb kimenet hibának számít részleges siker helyett, és az a program, amely nyitva tartja a kimenetét, a határideje lejártakor leáll.

## Beállítások
- A módosított beállítás azonnal érvénybe lép, amint mentésre került; ha a mentés nem sikerül, mindenhol az előző érték marad.

## Dango Server
- A Dango és a szerver közötti üzenetek, valamint a terminálok kimenete nemcsak darabszám, hanem méret szerint is korlátozott, így egy lassú kapcsolat nem töltheti meg a memóriát, egy munkamenet leállítása pedig mindig átjut.
- Minden kéréstípusnál kifejezetten meg van határozva, hogy érkezhet-e a hálózaton keresztül.

## iPhone
- A Claude-munkamenetek engedélykéréseire az iPhone-ról is válaszolhat a kártya bármely lehetőségével, például egy parancs engedélyezésével a teljes munkamenetre, akár még azelőtt, hogy az ügynök elnevezte volna a munkamenetét.
