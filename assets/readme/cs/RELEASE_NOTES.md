## Terminál
- Programy mohou zobrazovat obrázky: grafický protokol kitty s animacemi a zástupnými znaky Unicode, Sixel a vložené obrázky iTerm2. Nástroje jako `kitten icat`, `timg`, `chafa` a `img2sixel` fungují bez nastavení. Obrazové soubory se dekódují v izolovaném dekodéru.
- Programy mohou pomocí Glyph Protocol registrovat vlastní ikony a pomocí Ratty Graphics Protocol umisťovat do terminálu 3D modely (OBJ, STL, glTF).
- Oznámení, která programy posílají přes OSC 99 jako `kitten notify`, mohou mít tlačítka a přicházet potichu. Kliknutí, zvolené tlačítko i zavření se vrací programu, takže `kitten notify -w` skončí.
- Výstup s mnoha barvami je mnohem rychlejší, dlouhá historie si zachová všechny barvy, vykreslování omezuje opakovanou práci a při velkém množství výstupu má psaní přednost.

## Panel AI
- Instalace agenta z registru ACP už během stahování nezpomaluje panel AI: průběh se nyní aktualizuje pětkrát za sekundu místo s každým přečteným kouskem.
