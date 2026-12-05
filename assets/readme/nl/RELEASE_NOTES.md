## Editor
- Het opdrachtpalet (⇧⌘P) toont elke opdracht uit de menubalk met zijn toetscombinatie en menupad, en voert die uit zoals het menu dat doet.
- ‘Vergroot selectie’ (⌃⇧⌘→) en ‘Verklein selectie’ (⌃⇧⌘←) breiden de selectie stap voor stap uit naar de code eromheen en verkleinen haar weer. Invouwen, de structuur, het navigatiepad en vastgezet scrollen werken nu ook zonder taalserver voor Rust, Go, TypeScript, JavaScript, Python en JSON.
- Met meerdere cursors komt een accent dat met een dode toets is getypt of uit het menu van een ingedrukt gehouden toets is gekozen bij elke cursor terecht, en een cursor die erboven of eronder wordt toegevoegd, komt terecht waar de pijltoets hem zou brengen, ook naast emoji en op afgebroken regels.
- Bestanden van 20 MB en groter, en bestanden met een regel van meer dan 10.000 tekens zoals geminificeerde bundles, openen alleen-lezen zonder kleuren, invouwen en taalserver, met een melding boven de tekst.
- Typen in zeer grote bestanden gaat sneller: in een bestand van 10 MB verschijnt elke toets binnen ongeveer 11 ms.
- TypeScript en JavaScript tonen inlay-hints voor parameternamen en types.
- Go-buildtags die als `goBuildTags` in de `.dango/settings.json` van het project staan, bereiken gopls, zodat bestanden met buildvoorwaarden hun fouten en aanvullingen krijgen.

## Wijzigingen van buitenaf
- Een git checkout of een agent die veel bestanden tegelijk wijzigt, houdt de app niet meer op.
- Geopende bestanden in mappen die de bestandslijst nooit heeft uitgeklapt, volgen een wijziging op schijf meteen, niet pas wanneer Dango naar voren komt.
- Een editor zonder niet-bewaarde wijzigingen behoudt zijn cursor, de bovenste regel op het scherm en zijn herstelgeschiedenis wanneer een agent zijn bestand herschrijft.
- Een hernoeming over meerdere bestanden wordt in al die bestanden met één ⌘Z teruggedraaid, ook in bestanden die geen editor toont, zolang geen ervan sindsdien is gewijzigd.

## Knoppenbalk
- De branchknop heeft een vaste breedte, zodat wisselen van branch de knoppenbalk niet meer laat haperen; lange branchnamen worden ingekort.
