## Terminál
- Programy môžu zobrazovať obrázky: grafický protokol kitty s animáciami a zástupnými znakmi Unicode, Sixel a vložené obrázky iTerm2. Nástroje ako `kitten icat`, `timg`, `chafa` a `img2sixel` fungujú bez nastavenia. Obrazové súbory sa dekódujú v izolovanom dekodéri.
- Programy môžu cez Glyph Protocol registrovať vlastné ikony a cez Ratty Graphics Protocol umiestňovať do terminálu 3D modely (OBJ, STL, glTF).
- Upozornenia, ktoré programy posielajú cez OSC 99 ako `kitten notify`, môžu mať tlačidlá a prichádzať potichu. Kliknutie, zvolené tlačidlo aj zatvorenie sa vracajú programu, takže `kitten notify -w` skončí.
- Výstup s mnohými farbami je oveľa rýchlejší, dlhá história si zachová všetky farby, vykresľovanie obmedzuje opakovanú prácu a pri veľkom množstve výstupu má písanie prednosť.

## AI tab
- Inštalácia agenta z registra ACP už počas sťahovania nespomaľuje AI tab: priebeh sa teraz aktualizuje päťkrát za sekundu namiesto pri každom prečítanom kúsku.
