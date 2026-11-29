## Terminal
- Programi lahko prikazujejo slike: grafični protokol kitty z animacijami in nadomestnimi znaki Unicode, Sixel ter vdelane slike iTerm2. Orodja, kot so `kitten icat`, `timg`, `chafa` in `img2sixel`, delujejo brez nastavljanja. Slikovne datoteke se dekodirajo v izoliranem dekodirniku.
- Programi lahko prek Glyph Protocol registrirajo lastne ikone in prek Ratty Graphics Protocol v terminal postavijo 3D-modele (OBJ, STL, glTF).
- Obvestila, ki jih programi pošiljajo prek OSC 99 kot `kitten notify`, imajo lahko gumbe in prispejo tiho. Klik, izbrani gumb in zaprtje se vrnejo programu, zato se `kitten notify -w` konča.
- Izpis z veliko barvami je precej hitrejši, dolga zgodovina ohrani vse barve, izrisovanje ponavlja manj dela, pri obilnem izpisu pa ima prednost tipkanje.

## Zavihek AI
- Nameščanje agenta iz registra ACP med prenosom ne upočasnjuje več zavihka AI: napredek se zdaj posodobi petkrat na sekundo namesto ob vsakem prebranem kosu.
