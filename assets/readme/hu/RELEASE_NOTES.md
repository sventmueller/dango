## Software Factory
- Az „Új munkarendelés…” kis lap helyett egy piszkozatlapot nyit meg. A célt ugyanabban a szövegmezőben írja le, mint az AI-lapon, Markdownnal, és fájlokat, képeket és szöveget húzhat be vagy illeszthet be; az alkalmazás másolatot őriz róluk a munkarendelés mellett, és indulás előtt titkokat keres a szöveges mellékletekben.
- A menetet Ön választja: a „Tervezéssel” esetén előbb egy tervező írja meg a specifikációt, a „Közvetlen” azonnal elkezdi az építést.
- Tervezéssel a tervező kérdéseket tehet fel, amelyekre a lapon válaszol, vagy egy nagy célt két–nyolc részrendelésre bonthat. Létrehozásuk előtt összevonhatja, elvetheti vagy megjegyzéssel láthatja el őket; egy másiktól függő részrendelés megvárja, amíg azt átvették, majd az új állapoton indul.
- A munkarendelés lapja mutatja, mi történik éppen: a kört, az időt, a költséget és az utolsó eszközhívásokat. Az építő kérdései a szövegükkel és egy válaszmezővel jelennek meg, az engedélykérések a paranccsal, „Engedélyezés” és „Elutasítás” gombbal.
- A diffet magán a lapon nézi át: minden blokkot elfogad vagy elvet, a fájlokat megtekintettként jelöli, és az ellenőr megállapításait a blokkjuk mellett látja.
- A tesztjelentés két szintből áll: elöl a kritériumok, a sikeres ellenőrzőpontok és a költség, minden más a „Részletek” alatt.
- Egy megerősített ellenőrző parancsok nélküli projekt egy beállítással indul, amely felismeri őket, kiválaszthatja vele, mi legyen átmásolva, és saját worktree-ben próbafuttatást végez; csak egy zöld próbafuttatás erősíti meg a beállítást.
- Egyértelműbb nevek: „Tesztjelentés”, „Ellenőrzőpontok”, „Engedélyezett útvonalak” és „Segítő”. Az üres áttekintés elmagyarázza a munkarendelés négy lépését.

## AI-lap
- A Claude-lapokon a 10 másodpercnél tovább futó alügynök vagy shellparancs a háttérbe kerül, így a beszélgetés folytatódik, amíg dolgozik.
- A háttérben futó munkára mutató hivatkozás csak a Claude-lapokon jelenik meg, egyedül ott van hatása.
- A homokozó által elutasított Codex-parancs mostantól saját parancskártyaként jelenik meg, akkor is, ha a Codex egy szkriptből futtatta.
- Claude-előfizetéssel a törölt beszélgetés már nem mutat dolláros költséget.

## Munkaterületek
- A munkaterület üdvözlőlapja a projekt kezdőlapja: a neve, útvonala, ága, módosított fájljai és CI-állapota, az „Első lépések” új AI-szállal, terminállal, Gyors megnyitással és munkarendeléssel, valamint a „Folytatás” a mappa legutóbbi ügynök-munkameneteivel.
- Indításkor az ablak fél másodperc után megjelenik, sok munkaterülettel is: a képernyőn kívüli munkaterületek közvetlenül utána térnek vissza.
- A munkaterület-listában a kijelölés szürke marad, amikor a lista birtokolja a billentyűzetfókuszt.

## Szerkesztő
- A rust-analyzer beágyazott tippjei megjelennek, amint betöltötte a projektet, előzetes görgetés vagy gépelés nélkül.
