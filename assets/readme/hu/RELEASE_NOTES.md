## Terminál
- A programok képeket jeleníthetnek meg: a kitty grafikus protokollját animációkkal és Unicode-helyőrzőkkel, a Sixelt és az iTerm2 beágyazott képeit. Az olyan eszközök, mint a `kitten icat`, a `timg`, a `chafa` és az `img2sixel`, beállítás nélkül működnek. A képfájlokat az elkülönített dekódoló dekódolja.
- A programok a Glyph Protocollal saját ikonokat regisztrálhatnak, a Ratty Graphics Protocollal pedig 3D-modelleket (OBJ, STL, glTF) helyezhetnek el a terminálban.
- A programok által OSC 99-cel küldött értesítéseknek – ahogy a `kitten notify` is küldi őket – lehetnek gombjaik, és hang nélkül is érkezhetnek. A kattintás, a választott gomb és a bezárás visszajut a programhoz, így a `kitten notify -w` véget ér.
- A sok színt használó kimenet jóval gyorsabb, a hosszú előzmények megőrzik az összes színt, a megjelenítés kevesebb munkát ismétel meg, nagy kimenetnél pedig a gépelés élvez elsőbbséget.

## AI-lap
- Egy ügynök telepítése az ACP-jegyzékből már nem lassítja le az AI-lapot a letöltés alatt: az előrehaladás most másodpercenként ötször frissül, nem minden beolvasott darabnál.
