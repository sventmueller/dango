## Terminal
- Programme können Bilder zeigen: das Grafikprotokoll von kitty mit Animationen und Unicode-Platzhaltern, Sixel und die eingebetteten Bilder von iTerm2. Werkzeuge wie `kitten icat`, `timg`, `chafa` und `img2sixel` funktionieren ohne Einrichtung. Bilddateien werden im abgeschotteten Decoder dekodiert.
- Programme können über das Glyph Protocol eigene Symbole registrieren und über das Ratty Graphics Protocol 3D-Modelle (OBJ, STL, glTF) ins Terminal setzen.
- Mitteilungen, die Programme per OSC 99 schicken wie `kitten notify`, können Schaltflächen haben und leise kommen. Ein Klick, die gewählte Schaltfläche und das Schließen gehen an das Programm zurück, sodass `kitten notify -w` endet.
- Ausgabe mit vielen Farben ist deutlich schneller, ein langer Verlauf behält alle Farben, das Zeichnen wiederholt weniger Arbeit, und Tippen hat bei viel Ausgabe Vorrang.

## AI-Tab
- Einen Agenten aus dem ACP-Register zu installieren, bremst den AI-Tab während des Downloads nicht mehr aus: Der Fortschritt wird jetzt fünfmal pro Sekunde aktualisiert statt bei jedem gelesenen Stück.
