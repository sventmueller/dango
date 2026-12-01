## Terminál
- Změna velikosti okna, když je terminál posunutý zpět v historii, už Dango neshodí.
- Program, který do schránky pošle víc než 64 KB, v ní už nenechá useknutou část; Dango celý požadavek ignoruje.
- Opraven vzácný případ, kdy terminál po posunu nebo změně velikosti krátce zobrazil starší obrazovku.

## Panel AI
- Přihlášení ke Codexu nebo přes Codex k serveru MCP nyní oznámí, zda se povedlo, a otevřený dialog ukáže nový stav.

## Git
- Dango čte soubor `.git` repozitáře přesně jako Git, nejvýše 1 MiB a nikdy přes odkaz, takže připravený repozitář už Dango nedonutí číst gigabajty ani soubor, na který odkaz ukazuje.
