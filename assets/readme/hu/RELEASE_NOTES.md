## Szerkesztő
- A Shift-Tab egy szinttel csökkenti az érintett sorok behúzását, megtartja a teljes sorokra kiterjedő kijelölést, és a Tabhoz hasonlóan egyetlen visszavonási lépés; a kijelölés üres sorai változatlanok maradnak, így a Shift-Tab visszacsinálja a Tabot.
- Az Enter behúz a blokkot nyitó szavak után, a blokkot záró szavak pedig visszaállnak a blokk kezdetének mélységére; Pythonban a `return`, `pass`, `raise`, `break` vagy `continue` utáni sor egy szinttel visszalép.
- A CSS, az SCSS és a Less teljes színezést kap: szelektorok, tulajdonságok, értékek, mértékegységek és at-szabályok, például a `@font-face`. A Lua ott, ahol egyetlen lexer sem színezi, a nyelvi szerverétől kapja a színeit.
- A nyelvi szerverrel vagy a projekt Prettierjével végzett formázás a kurzort és a kijelölést azokon a karaktereken hagyja, amelyeket nem módosít, és megtartja a fájl végi sortörést; a „Dokumentum formázása” és az „Átnevezés” csak ott érhető el, ahol egy szerver vagy a Prettier el tudja végezni.
- A fájl a kurzorral az elején nyílik meg; egy Latin-1 kódolású fájl megmondja, miért nyílik meg csak olvashatóként; a Dangón kívül módosított vagy törölt fájl sávja a jobb szélen tartja a gombjait.
- A több kurzorral végzett gépelés ugyanúgy vonható vissza, mint az egy kurzorral végzett, a kódban a dupla szóköz már nem válik ponttá, és a ⌥⇧F formázza a dokumentumot ahelyett, hogy „Ï” karaktert írna.
- A sor végi Blame azonnal megjelenik, amint a kurzor odaér, nem csak a sor szerkesztése után, korlátozott módban pedig a szintaxisszínek azonnal láthatók.
- A Markdown-előnézet az „Ugrás a definícióra” után is a teljes dokumentumot mutatja, nem csak a címsorát.

## Nyelvi szerverek
- A rámutatáskor megjelenő információk a kódot, a címsorokat, a kiemeléseket és a HTML-karaktereket önmagukként mutatják, backtickek, csillagok és `&lt;` nélkül; a nyitott információk alatti szóra kattintva oda kerül a kurzor, és az információk eltűnnek, ha egy visszavonás megváltoztatja a szövegüket.
- A hibaüzenet akkor is megjelenik, amikor a mutató a problémán pihen, nem csak akkor, amikor odaugrik.
- Az aláírássúgó megnyílik, ha egy kiegészítés egy hívás belsejében hagyja a kurzort, követi a kurzort, ha egy előtte álló beágyazott tipp szélessége megváltozik, a dokumentációját formázott szövegként mutatja, lépést tart, ha gyorsabban gépel, mint ahogy a szerver válaszol, és Javában is működik.
- A kiegészítési listák bezárulnak, ha a kurzor máshová kerül, és egy két szerverrel működő fájl, például a CSS az Emmettel, a második szerver bejegyzéseit listázza, ha az elsőnek nincs egy sem. A Lua-kiegészítések beszúrják a zárójeleiket és helyőrzőiket, és a Lua beágyazott tippeket mutat.
- A gyorsjavítások kihagyják a szerver által letiltott refaktorálásokat; a CSS-szerver javításai érvényesülnek; a gopls és a clangd szerverrel végzett átnevezés azokat a fájlokat is eléri, amelyek egyik szerkesztőben sincsenek megnyitva, másodszorra is.
- A „Gyors megnyitás” egy szerkesztő szerverének futása közben `#` jellel szimbólumokat keres, a `file:line` helyre ugrik, megtalálja a Git által követett fájlokat akkor is, ha egy kizárási szabály lefedi őket, és a kiválasztott szimbólumot kijelölt névvel nyitja meg; a „Vissza” egyetlen lépés, miután az „Ugrás a definícióra” egy újonnan megnyitott fájlba vitt.
- Az állapotsor HTML-hez és CSS-hez a hiányzó fő szerver telepítését ajánlja fel egy második helyett.

## Futtatás, tesztelés és hibakeresés
- A go test és a nextest tesztkimenete szövegként olvasható, és „A tesztfuttatás kimenete” az elején nyílik meg; a felhasználó által leállított teszt már nem számít sikertelennek.
- A „Tesztek keresése” a nextesttel kilistázza a teszteket; egy tesztelőeszköz nélküli mappa, vagy olyan, amelynek eszköze nem tud listázni (Python pytest nélkül), üres panel helyett megmondja, miért; a puszta listázás után a panelen „Még nem futott teszt” áll.
- A „Teszt hibakeresése” a teszt saját csomagjának Rust-tesztprogramját építi fel, és egy sikertelen Python-tesztnél egyszer áll meg, nem még egyszer a pytest kilépésekor.
- A hibakereső a jelenlegi eszközláncokkal megáll egy Rust-panicnál, megjeleníti a Go-programok kimenetét, elkülöníti az adapter üzeneteit a program kimenetétől, és 200 000 sornyi kimenet mellett is gyorsan reagál.
- Két azonos nevű változó külön-külön sorban jelenik meg; egy hiányzó hibakereső adapter megnevezi a nyelvet; a módosított `launch.json` azonnal megjelenik a menüben, és a kiválasztott konfiguráció látszik a menüjében.
- A margón lévő tesztikon már nincs levágva, és a rákattintás a tesztet futtatja ahelyett, hogy töréspontot állítana be.

## Ügynökök
- Az ügynökpanel „Még nincs munkamenet” üzenetet mutat, és lehetőséget ad egy munkamenet indítására, amíg egy mappának nincs egy sem.
- Visszatekerés után egyetlen fájl „1 fájl visszaállítva” formában jelenik meg, egy beszélgetés egyszer látszik a „Folytatás” alatt, egy OpenCode-hiba egyszer jelenik meg, és egy visszatekert Codex- vagy OpenCode-lap újraindítás után a saját ügynökével tér vissza.
- A folytatott Claude-munkamenet megtartja minden bejegyzés saját idejét; az átnevezett Claude-munkamenet és az archivált, de nyitott AI-lap újraindítások után is visszatér; a Claude sikertelen indítása egyszer mutatja a hibáját.
- Az AI beviteli mező lapváltás után átveszi a szerkesztő aktuális kijelölését, és egy OpenCode-hiba már nem ajánlja fel a Claude-ba való bejelentkezést.
- Egy Claude-lapon a /mcp megnyitja az MCP-áttekintést, a puszta /config pedig a beállításokat; az ügynökök áttekintőiben a hosszú nevek tördelődnek ahelyett, hogy levágódnának.

## Software Factory
- Egy munkarendelés állomássávja olyan széles, mint az állomásai, az „Elfogadás” állomást elfogadáskor elértnek számítja, és a „9 perce” felirata akkor is tovább számol, ha nem fut munkarendelés.
- Az „Új munkarendelés” űrlap az ablak szélesítése nélkül elfér benne, szürkével mutatja, mi hiányzik még, amíg nem ír be valamit, és az üres „Ellenőrző parancs” mezője megtartja, amit begépel.
- A rangsor gombjai csak ott aktívak, ahol csinálnak valamit, a beállítás megerősítő gombja pedig csak akkor látszik elsődlegesnek, amikor már csinál valamit.

## Fájlok, lapok és ablakok
- A Fájlok panel „A mappa nem található” üzenetet mutat, ha a megnyitott mappát átnevezik vagy törlik, és újra listázza, amint visszakerül; egy olvasási jog nélküli mappa ezt jelzi; a dupla kattintás a fájlt a saját lapján tartja.
- A lapsávra történő kattintások a mutató alatti lapot érik el visszaállított munkaterületekkel történt újraindítás után, vagy ha egy fájl háttérben lévő munkaterületen nyílik meg, és a lapok megtartják az ikonjaikat; egy háttérben lévő lap jelzi a mentetlen módosításokat.
- A „+” gombbal nyitott új lap ott nyílik meg, ahol az ablak most áll; az „Összes ablak egyesítése” minden ablakot a tartalmával együtt egyesít; a ⌘W bezárja a beállításokat és az ACP-jegyzék ablakát.
- Az indításkor visszaállított munkaterületek megtartják a lapjaik sorrendjét, és visszahozzák a kép-, PDF- és rajzlapokat; egy háttérben lévő munkaterület bizalmi kérdése megvárja, amíg a munkaterület előtérbe kerül.
- A projektszintű csere azokat a fájlokat is eléri, amelyek visszaállított lapja még nem volt látható, és a parancspaletta az aktuális lapon az oldalsáv és az Inspektor előtt nyílik meg.

## Terminál és Git
- Az összecsukott blokk „⋯ 3 sor elrejtve” felirata kattintásra kibomlik, és a parancsblokk sávja már nem takarja el a parancsot.
- Egy elutasított ágváltás után a Git panel az aktuális ágat mutatja; egy AI által írt commitüzenet visszavonása a hozzá tartozó megjegyzést is eltávolítja.

## Beállítások
- Az árak és a költségkeretek tizedesvesszővel jelennek meg, ahol a területi beállítás azt használja; a megnyitott beállításablak azonnal mutatja a másik Macen, a menükben vagy az oldalsávon végzett módosításokat.
- A „Claude mentett szabályai” teljes egészében mutatja a „Vonatkozik” oszlopot.

## Alkalmazás
- Ha a Dangót a kilépés után rögtön újra megnyitja, elindul, ahelyett hogy egy azonnal eltűnő ablakot mutatna; a kilépés már nem jelzi egy távoli munkaterület kapcsolatának végét, a mentetlen módosítások párbeszédablaka pedig néven nevez egyetlen fájlt, és „Mentés” gombot kínál.
- Miután megbízott egy mappában, az állapotsor már nem írja, hogy a javaslatok csak megbízható mappákban futnak.
- A távoli kapcsolat párbeszédablaka elmondja, hogy a Git, a tesztek, a konténerek és a hibakereső a szerveren fut, amint engedélyezi, a Konténerek panel pedig naprakészen tartja egy konténer korát.
- Az angol szövegek a macOS-hez hasonlóan szóköz nélkül írják a „…” jelet, a jobbról balra író nyelvekben pedig a fájlfa és a keresés nyilai a helyes irányba mutatnak.
- A JSON beolvasását a serde_json 1.0.157 végzi, amely két nyilvánosságra hozott sebezhetőséget javít a nem megbízható bemenetek elemzésében.
