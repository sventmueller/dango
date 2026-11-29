## Terminal
- Programmer kan vise billeder: kittys grafikprotokol med animationer og Unicode-pladsholdere, Sixel og indlejrede billeder fra iTerm2. Værktøjer som `kitten icat`, `timg`, `chafa` og `img2sixel` virker uden opsætning. Billedfiler afkodes i den isolerede dekoder.
- Programmer kan registrere deres egne ikoner via Glyph Protocol og placere 3D-modeller (OBJ, STL, glTF) i terminalen via Ratty Graphics Protocol.
- Notifikationer, som programmer sender med OSC 99 ligesom `kitten notify`, kan have knapper og komme stille. Et klik, den valgte knap og lukningen sendes tilbage til programmet, så `kitten notify -w` slutter.
- Output med mange farver er meget hurtigere, en lang historik beholder alle sine farver, visningen gentager mindre arbejde, og indtastning får forrang ved store mængder output.

## AI-fane
- Installation af en agent fra ACP-registret gør ikke længere AI-fanen langsom under overførslen: Fremskridtet opdateres nu fem gange i sekundet i stedet for ved hvert læst stykke.
