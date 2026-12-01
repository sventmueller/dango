## Terminal
- Å endre størrelse på et vindu mens en terminal er rullet tilbake i historikken sin, får ikke lenger Dango til å krasje.
- Et program som sender mer enn 64 KB til utklippstavlen, etterlater ikke lenger en avkuttet del der; Dango ignorerer hele forespørselen.
- Et sjeldent tilfelle der en terminal kort viste en eldre skjerm etter rulling eller endring av størrelse, er rettet.

## KI-fane
- Pålogging på Codex, eller på en MCP-tjener via Codex, sier nå om den lyktes, og en åpen dialog viser den nye tilstanden.

## Git
- Dango leser `.git`-filen i et repository nøyaktig slik Git gjør, maksimalt 1 MiB av den og aldri gjennom en lenke, slik at et preparert repository ikke lenger kan få Dango til å lese gigabyte eller en fil lenken peker til.
