## Editor
- Velmi velké soubory se otevírají s mnohem menší spotřebou paměti: soubor o velikosti 100 MB nyní zabere asi 300 MB místo více než 540 MB.
- Soubory s více než asi 600 000 řádky zobrazí všechny své řádky; dosud zůstal editor níže prázdný a skok na konec nic nezobrazil.
- Psaní v dlouhém souboru s jazykovým serverem už nezadrhává: editor znovu obarví obrazovku jen tehdy, když se diagnostika serveru skutečně změní, ne po každém stisku klávesy.
- Každý stisk klávesy stojí méně, i při velkém množství diagnostiky na konci řádků.
- V souboru Python funguje sbalování hned po otevření, podle odsazení, dokud není načtena struktura souboru.

## Agenti
- Zastavení relace Claude, která na ničem nepracuje, už nehlásí chybu.
