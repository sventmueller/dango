## Editor
- Paleta příkazů (⇧⌘P) zobrazí každý příkaz z řádku nabídek s jeho klávesovou zkratkou a cestou v nabídce a provede ho stejně jako nabídka.
- „Rozšířit výběr“ (⌃⇧⌘→) a „Zúžit výběr“ (⌃⇧⌘←) krok za krokem rozšiřují výběr na okolní kód a zase ho zužují. Sbalování, osnova, drobečková navigace a pevné posouvání teď fungují i bez jazykového serveru pro Rust, Go, TypeScript, JavaScript, Python a JSON.
- S více kurzory se akcent napsaný mrtvou klávesou nebo vybraný z nabídky podržené klávesy vloží u každého kurzoru a kurzor přidaný nad nebo pod skončí tam, kam by ho poslala šipka, i vedle emoji a na zalomených řádcích.
- Soubory o velikosti 20 MB a více a soubory s řádkem delším než 10 000 znaků, jako jsou minifikované bundly, se otevřou jen pro čtení, bez barev, sbalování a jazykového serveru, s upozorněním nad textem.
- Psaní ve velmi velkých souborech je rychlejší: v souboru o velikosti 10 MB se každá klávesa zobrazí zhruba do 11 ms.
- TypeScript a JavaScript zobrazují vložené nápovědy pro názvy a typy parametrů.
- Build tagy Go nastavené jako `goBuildTags` v souboru `.dango/settings.json` projektu se dostanou ke gopls, takže soubory s podmínkami sestavení dostanou své chyby a doplňování.

## Změny zvenčí
- Git checkout nebo agent, který mění mnoho souborů najednou, už aplikaci nezdržuje.
- Otevřené soubory ve složkách, které seznam souborů nikdy nerozbalil, sledují změnu na disku okamžitě, ne až když se Dango dostane do popředí.
- Editor bez neuložených změn si ponechá kurzor, řádek na horním okraji obrazovky i historii vracení, když agent přepíše jeho soubor.
- Přejmenování napříč více soubory se jedním ⌘Z vrátí ve všech, i v souborech, které žádný editor nezobrazuje, pokud se mezitím žádný z nich nezměnil.

## Panel nástrojů
- Tlačítko větve má pevnou šířku, takže přepnutí větve už panel nástrojů nerozhoupe; dlouhé názvy větví se zkracují.
