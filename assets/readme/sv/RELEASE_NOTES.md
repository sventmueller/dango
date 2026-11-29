## Terminal
- Program kan visa bilder: kittys grafikprotokoll med animationer och Unicode-platshållare, Sixel och infogade bilder från iTerm2. Verktyg som `kitten icat`, `timg`, `chafa` och `img2sixel` fungerar utan inställningar. Bildfiler avkodas i den isolerade avkodaren.
- Program kan registrera egna symboler via Glyph Protocol och placera 3D-modeller (OBJ, STL, glTF) i terminalen via Ratty Graphics Protocol.
- Notiser som program skickar med OSC 99, som `kitten notify` gör, kan ha knappar och komma tyst. Ett klick, den valda knappen och stängningen skickas tillbaka till programmet, så `kitten notify -w` avslutas.
- Utdata med många färger går mycket snabbare, en lång historik behåller alla sina färger, renderingen upprepar färre moment och skrivandet prioriteras när utmatningen är omfattande.

## AI-flik
- Att installera en agent från ACP-registret gör inte längre AI-fliken långsam under hämtningen: förloppet uppdateras nu fem gånger per sekund i stället för vid varje läst bit.
