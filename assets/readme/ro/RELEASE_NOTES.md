## Terminal
- Programele pot afișa imagini: protocolul grafic kitty cu animații și substituenți Unicode, Sixel și imaginile încorporate iTerm2. Instrumente precum `kitten icat`, `timg`, `chafa` și `img2sixel` funcționează fără configurare. Fișierele imagine sunt decodate în decodorul izolat.
- Programele pot înregistra pictograme proprii prin Glyph Protocol și pot plasa modele 3D (OBJ, STL, glTF) în terminal prin Ratty Graphics Protocol.
- Notificările pe care programele le trimit prin OSC 99, așa cum face `kitten notify`, pot avea butoane și pot sosi fără sunet. Un clic, butonul ales și închiderea ajung înapoi la program, astfel încât `kitten notify -w` se încheie.
- Ieșirea cu multe culori este mult mai rapidă, un istoric lung își păstrează toate culorile, randarea repetă mai puține operații, iar tastarea are prioritate când volumul ieșirii este mare.

## Filă IA
- Instalarea unui agent din Registrul ACP nu mai încetinește fila IA cât durează descărcarea: progresul se actualizează acum de cinci ori pe secundă în loc de la fiecare fragment citit.
