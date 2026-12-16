## Munkaterületek szervereken
- Minden munkaterület mostantól pontosan egy szerveren él, a Maced saját szerverén vagy egy Linux-hoszton, és minden kliens annak a szervernek a listáját mutatja: csatlakoztasd a Mac-appot vagy az iPhone-appot egy szerverhez, és a munkaterületei ott vannak, anélkül hogy újra hozzá kellene adnod őket.
- A Mac-app és az iPhone-app is létrehoz és eltávolít munkaterületeket egy szerveren. Egy munkaterület eltávolítása soha nem törli a mappáját; ha még futnak benne terminálok vagy ügynökök, a Dango megnevezi őket, és rákérdez, mielőtt leállítja őket.
- A szerver hozzáadása és a munkaterület létrehozása mostantól külön lépés, így egy szerver üresen is indulhat. Az iPhone-on egy új munkaterület a szerver felhasználói mappájában választ mappát, újat is létrehozhat, és Face ID-t vagy a kódodat kéri, mielőtt megbízik benne.
- Linuxon az `ide-server workspace list|add|remove|rename|trust` ugyanezt teszi a parancssorból.
- A meglévő munkaterületek, megbízható mappák és ablakelrendezések az első indításkor átkerülnek.
- Az oldalsávban egy távoli munkaterület a kapcsolódási kapcsoló helyett `ssh://account:folder` formában mutatja a címét, narancssárgán, amíg nincs kapcsolat, és pirosan, ha a kapcsolódás sikertelen volt; az Újrakapcsolódás, a Leválasztás és a Kapcsolat szerkesztése a helyi menüjében található.

## iPhone
- A PDF-ek, képek, Office-dokumentumok és más fájlok, amelyeket az iPhone előnézetben mutat, ismét megnyílnak azoknak a szervereknek a munkaterületein, amelyeket az iPhone közvetlenül elér; korábban csak az iCloudon keresztül érkeztek, amelyet egy Linux-szerver nem használ.

## Ügynökök
- A Dango beépített ügynökének minden köre után az AI-lap ezt mutatja: „N fájl módosítva · Ellenőrzés”: minden módosítást megtarthatsz vagy elvethetsz, visszavonhatod az elvetést, és dupla kattintással helyben szerkesztheted egy részét.
- A Dango ügynöke többé nem írhat a `.git` mappába, és nem olvashatja a tárolt hitelesítő adatokat, még akkor sem, ha minden engedélyt megadtál, és elutasítja azokat a parancsokat, amelyek törölnék a felhasználói mappádat, a projektet vagy a lemezt.
- A Dango ügynökének egy shellparancsa hálózati hozzáférést vagy további írható mappákat kérhet erre az egy parancsra; ezt egyszer, az egész szálra vagy egyáltalán nem engedélyezed.
- A Dango ügynöke megbízhatóbban szerkeszt: több csere egy lépésben, a behúzás türelmes egyeztetése, és egyértelmű hiba, ha a fájl megváltozott, mióta beolvasta. A nyelvi szervereken keresztül definíciókat és hivatkozásokat is talál, szimbólumokat nevez át, és kódműveleteket alkalmaz.
- Ellenőrizve a Claude Code 2.1.348-as és a Codex 0.178.0-s verziójával.

## Szerkesztő
- A margó két árnyalatban mutatja az előkészített és a nem előkészített módosításokat, a felugró ablaka pedig előkészít egy módosítást, visszavonja az előkészítését vagy visszaállítja.
- Egy új Problémák panel fájlonként gyűjti össze a nyelvi szerverek diagnosztikáit és a terminálkimenetben talált hibákat, súlyosság és forrás szerint szűrhetően.
- A kurzor alatti szimbólum előfordulásai ki vannak emelve, az olvasások és az írások két árnyalatban, a definíciók fölött pedig code lensek jelennek meg.
- Ha a fájlfában átnevezel egy fájlt, frissülnek a rá hivatkozó importok, ahol a nyelvi szerver ezt támogatja.
- Hivatkozás másolása az aktuális sorra vagy egy commitra a következőkhöz: GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps és sourcehut.
- A Vim mód szövegobjektumként ismeri a függvényeket, az osztályokat, a megjegyzéseket és a behúzást.
- Egyéni feladatok változókkal a projekt vagy az összes projekt `tasks.json` fájljából, a Feladat futtatása és az Utolsó feladat ismételt futtatása paranccsal; a `.vscode/tasks.json` importálható.
- A hibakereső szüneteltetés közben módosítja a változókat, és kiegészíti a bevitelt a konzoljában, ahol az adapter ezt támogatja.

## Git
- A push, a pull és a fetch egy párbeszédpanelen kér jelszót vagy jelmondatot, ha a Gitnek szüksége van rá, és egy HTTPS-jelszót a kulcskarikában is megőrizhet.
- Ha 500-nál kevesebb fájl módosult, a Git csak ezeknek a fájloknak az állapotát olvassa be, így a nagy tárolók is gyorsan reagálnak.

## Projektek
- Megbízható mappákban a Dango betölti a `direnv` (`.envrc`) és a `mise` (`mise.toml`) környezetét a terminálokhoz, a feladatokhoz és a nyelvi szerverekhez.
- Ha nincs telepítve megfelelő Node, a Dango felajánlja, hogy letölt egy ellenőrzött LTS-verziót a JavaScript és TypeScript nyelvi szerverekhez és a hibakeresőhöz.

## Megbízhatóság
- A Dango észreveszi, ha lefagy vagy váratlanul kilépett, rögzíti ezt a naplójában, és a következő indításkor jelentést ajánl fel; minden a Maceden marad.
- A kilépés már nem vár egy olyan munkaterületről szóló hibaüzenet mögött, amely kilépés közben jelenik meg.
- Ha egy több fájlra kiterjedő átnevezést közvetlenül utána visszavonsz, a nem megnyitott fájlok is visszaállnak.
- A terminál már nem hagyja abba a rajzolást, ha több ablak ugyanabban a pillanatban kéri a betűtípusát.
- A saját billentyűparancsaidban átnevezett parancsok automatikusan átkerülnek.
- Miután dupla kattintással megnyitottál egy fájlt a fájlfában, a következő kattintás már nem vész el: a PDF-ek, Word-dokumentumok és archívumok lapjai ismét az első kattintásra bezáródnak a bezárás gombbal.
