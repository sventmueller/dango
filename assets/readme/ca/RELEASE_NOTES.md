## Terminal
- Els programes poden mostrar imatges: el protocol gràfic de kitty amb animacions i marcadors Unicode, Sixel i les imatges integrades d’iTerm2. Eines com `kitten icat`, `timg`, `chafa` i `img2sixel` funcionen sense configuració. Els fitxers d’imatge es descodifiquen al descodificador aïllat.
- Els programes poden registrar les seves pròpies icones amb el Glyph Protocol i col·locar models 3D (OBJ, STL, glTF) al terminal amb el Ratty Graphics Protocol.
- Les notificacions que els programes envien amb OSC 99, com fa `kitten notify`, poden tenir botons i arribar en silenci. Un clic, el botó triat i el tancament tornen al programa, de manera que `kitten notify -w` acaba.
- La sortida amb molts colors és molt més ràpida, un historial llarg conserva tots els colors, el dibuix repeteix menys feina i l’escriptura té prioritat quan hi ha molta sortida.

## Pestanya d’IA
- Instal·lar un agent des del Registre d’ACP ja no alenteix la pestanya d’IA mentre dura la baixada: ara el progrés s’actualitza cinc vegades per segon en lloc de fer-ho amb cada fragment llegit.
