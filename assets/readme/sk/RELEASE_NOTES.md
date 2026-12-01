## Terminál
- Zmena veľkosti okna, keď je terminál posunutý späť v histórii, už Dango nezhodí.
- Program, ktorý do schránky pošle viac ako 64 KB, v nej už nenechá odrezanú časť; Dango celú požiadavku ignoruje.
- Opravený zriedkavý prípad, keď terminál po posunutí alebo zmene veľkosti nakrátko zobrazil staršiu obrazovku.

## AI tab
- Prihlásenie do Codexu alebo cez Codex na server MCP teraz oznámi, či sa podarilo, a otvorený dialóg ukáže nový stav.

## Git
- Dango číta súbor `.git` repozitára presne ako Git, najviac 1 MiB a nikdy cez odkaz, takže pripravený repozitár už Dango neprinúti čítať gigabajty ani súbor, na ktorý odkaz ukazuje.
