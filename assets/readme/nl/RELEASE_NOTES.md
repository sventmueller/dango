## Terminal
- Programma’s kunnen afbeeldingen tonen: het grafische protocol van kitty met animaties en Unicode-plaatshouders, Sixel en inline-afbeeldingen van iTerm2. Tools zoals `kitten icat`, `timg`, `chafa` en `img2sixel` werken zonder instellingen. Afbeeldingsbestanden worden gedecodeerd in de afgeschermde decoder.
- Programma’s kunnen via het Glyph Protocol eigen pictogrammen registreren en via het Ratty Graphics Protocol 3D-modellen (OBJ, STL, glTF) in de terminal plaatsen.
- Meldingen die programma’s met OSC 99 sturen, zoals `kitten notify` doet, kunnen knoppen hebben en stil binnenkomen. Een klik, de gekozen knop en het sluiten gaan terug naar het programma, zodat `kitten notify -w` eindigt.
- Uitvoer met veel kleuren is veel sneller, een lange geschiedenis behoudt al zijn kleuren, de weergave doet minder dubbel werk en typen krijgt voorrang bij veel uitvoer.

## AI-tabblad
- Een agent installeren uit het ACP-register vertraagt het AI-tabblad niet meer tijdens de download: de voortgang wordt nu vijf keer per seconde bijgewerkt in plaats van bij elk gelezen stuk.
