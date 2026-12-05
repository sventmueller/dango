## Editor
- Veľmi veľké súbory sa otvárajú s oveľa menšou spotrebou pamäte: súbor s veľkosťou 100 MB teraz zaberie asi 300 MB namiesto viac ako 540 MB.
- Súbory s viac ako približne 600 000 riadkami zobrazia všetky svoje riadky; doteraz zostal editor nižšie prázdny a skok na koniec nič nezobrazil.
- Písanie v dlhom súbore s jazykovým serverom sa už nezasekáva: editor znova vyfarbí obrazovku, len keď sa diagnostika servera skutočne zmení, nie po každom stlačení klávesu.
- Každé stlačenie klávesu stojí menej, aj pri veľkom množstve diagnostiky na konci riadkov.
- V súbore Python funguje zbaľovanie hneď po otvorení, podľa odsadenia, kým sa nenačíta štruktúra súboru.

## Agenti
- Zastavenie relácie Claude, ktorá na ničom nepracuje, už nehlási chybu.
