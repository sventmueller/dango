## Terminal
- Programi mogu prikazivati slike: grafički protokol kittyja s animacijama i Unicode rezerviranim znakovima, Sixel i ugrađene slike iz iTerm2. Alati poput `kitten icat`, `timg`, `chafa` i `img2sixel` rade bez postavljanja. Slikovne datoteke dekodiraju se u izoliranom dekoderu.
- Programi mogu putem Glyph Protocola registrirati vlastite ikone i putem Ratty Graphics Protocola postaviti 3D modele (OBJ, STL, glTF) u terminal.
- Obavijesti koje programi šalju putem OSC 99, kao `kitten notify`, mogu imati gumbe i stizati tiho. Klik, odabrani gumb i zatvaranje vraćaju se programu, pa `kitten notify -w` završava.
- Ispis s mnogo boja znatno je brži, duga povijest zadržava sve boje, iscrtavanje manje ponavlja posao, a tipkanje ima prednost kad ima puno izlaza.

## AI kartica
- Instaliranje agenta iz ACP registra više ne usporava AI karticu tijekom preuzimanja: napredak se sada osvježava pet puta u sekundi umjesto pri svakom pročitanom dijelu.
