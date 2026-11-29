## Terminal
- Programmer kan vise bilder: kittys grafikkprotokoll med animasjoner og Unicode-plassholdere, Sixel og innebygde bilder fra iTerm2. Verktøy som `kitten icat`, `timg`, `chafa` og `img2sixel` fungerer uten oppsett. Bildefiler dekodes i den isolerte dekoderen.
- Programmer kan registrere egne ikoner via Glyph Protocol og plassere 3D-modeller (OBJ, STL, glTF) i terminalen via Ratty Graphics Protocol.
- Varsler som programmer sender med OSC 99, slik `kitten notify` gjør, kan ha knapper og komme lydløst. Et klikk, knappen som ble valgt, og lukkingen sendes tilbake til programmet, så `kitten notify -w` avsluttes.
- Utdata med mange farger er mye raskere, en lang historikk beholder alle fargene, visningen gjentar mindre arbeid, og skriving har forrang når det kommer mye utdata.

## KI-fane
- Å installere en agent fra ACP-registeret gjør ikke lenger KI-fanen treg mens nedlastingen pågår: Fremdriften oppdateres nå fem ganger i sekundet i stedet for ved hver bit som leses.
