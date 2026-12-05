## Szerkesztő
- A parancspaletta (⇧⌘P) a menüsor minden parancsát felsorolja a billentyűparancsával és a menüútvonalával együtt, és ugyanúgy futtatja, mint a menü.
- A „Kijelölés bővítése” (⌃⇧⌘→) és a „Kijelölés szűkítése” (⌃⇧⌘←) lépésről lépésre kiterjeszti a kijelölést a körülötte lévő kódra, majd újra szűkíti. Az összecsukás, a vázlat, a navigációs útvonal és a rögzített görgetés mostantól nyelvi szerver nélkül is működik Rust, Go, TypeScript, JavaScript, Python és JSON esetén.
- Több kurzor esetén a holt billentyűvel beírt vagy egy lenyomva tartott billentyű menüjéből választott ékezet minden kurzornál megjelenik, a fölé vagy alá hozzáadott kurzor pedig oda kerül, ahová a nyílbillentyű vinné, emojik mellett és tördelt sorokban is.
- A 20 MB-os vagy nagyobb fájlok, valamint a 10 000 karakternél hosszabb sort tartalmazó fájlok, például a minifikált bundle-ök, csak olvasható módban nyílnak meg, színek, összecsukás és nyelvi szerver nélkül, a szöveg fölött egy értesítéssel.
- A gépelés nagyon nagy fájlokban gyorsabb: egy 10 MB-os fájlban minden billentyű nagyjából 11 ms-on belül megjelenik.
- A TypeScript és a JavaScript beágyazott tippeket mutat a paraméterek nevéhez és típusához.
- A projekt `.dango/settings.json` fájljában `goBuildTags` néven megadott Go build tagek eljutnak a goplshoz, így a build-feltételeket tartalmazó fájlok is megkapják a hibáikat és a kiegészítéseiket.

## Kívülről érkező változások
- Egy git checkout vagy egy ügynök, amely egyszerre sok fájlt módosít, már nem tartja fel az appot.
- A nyitott fájlok olyan mappákban, amelyeket a fájllista soha nem bontott ki, azonnal követik a lemezen történt változást, nem csak akkor, amikor a Dango előtérbe kerül.
- Egy mentetlen módosítások nélküli szerkesztő megtartja a kurzorát, a képernyő tetején lévő sort és a visszavonási előzményeit, amikor egy ügynök újraírja a fájlját.
- Egy több fájlra kiterjedő átnevezés egyetlen ⌘Z-vel mindegyikben visszavonható, azokban a fájlokban is, amelyeket egyetlen szerkesztő sem mutat, ha azóta egyik sem változott.

## Eszközsor
- Az ág gomb rögzített szélességű, így az ágváltás már nem akasztja meg az eszközsort; a hosszú ágnevek rövidítve jelennek meg.
