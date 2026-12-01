## Terminal
- Dango se ob spreminjanju velikosti okna, medtem ko je terminal pomaknjen nazaj v zgodovini, ne sesuje več.
- Program, ki v odložišče pošlje več kot 64 KB, tam ne pusti več odrezanega dela; Dango prezre celotno zahtevo.
- Odpravljen je redek primer, ko je terminal po pomikanju ali spreminjanju velikosti za trenutek prikazal starejši zaslon.

## Zavihek AI
- Prijava v Codex ali prek Codexa v strežnik MCP zdaj sporoči, ali je uspela, odprto pogovorno okno pa pokaže novo stanje.

## Git
- Dango prebere datoteko `.git` repozitorija natanko tako kot Git, največ 1 MiB in nikoli prek povezave, zato pripravljen repozitorij ne more več doseči, da bi Dango bral gigabajte ali datoteko, na katero kaže povezava.
