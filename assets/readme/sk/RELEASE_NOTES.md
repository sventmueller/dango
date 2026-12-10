## iPhone
- Telefón zobrazuje pracovné priestory v poradí bočného panela Macu a každú spustenú kópiu Danga vo vlastnej sekcii; ukončená kópia zmizne zo zoznamu do troch minút.
- Textové súbory do 256 KB sa dajú upravovať v telefóne; uloženie sa na Mac dostane len vtedy, keď sa tam súbor nezmenil a žiadny editor ho nedrží neuložený. Obrázky, PDF, zvuk, video, písma a kancelárske dokumenty do 20 MB sa otvoria v náhľade.
- Opravy z testovania v telefóne: vetva sleduje commit alebo push, príkaz zastavený pomocou Ctrl-C sa už nepočíta ako neúspešný, otázka upozorní až vtedy, keď sú pripravené odpovede, a zoznam pracovných priestorov vysvetlí chýbajúci účet iCloud alebo Mac, namiesto toho aby zostal prázdny.
- Hlasové ovládanie odpovedá stručnejšie: už neopakuje ani nepotvrdzuje, čo ste povedali, a pri prompte uvádza len vlákno, kam ide. Odpovedá v jazyku, ktorým hovoríte, inak v jazyku aplikácie, a diktát sa prepisuje v jazyku aplikácie.

## CI
- Stav CI pracovného priestoru na Macu aj telefóne započítava len najnovší beh každého workflow, takže staršie zlyhanie, ktoré neskorší beh opravil, sa už nezobrazuje ako zlyhané.
