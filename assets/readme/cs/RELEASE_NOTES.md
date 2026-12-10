## iPhone
- Telefon zobrazuje pracovní prostory v pořadí postranního panelu Macu a každou spuštěnou kopii Danga ve vlastní sekci; ukončená kopie zmizí ze seznamu do tří minut.
- Textové soubory do 256 KB lze upravovat v telefonu; uložení se na Mac dostane jen tehdy, když se tam soubor nezměnil a žádný editor ho nedrží neuložený. Obrázky, PDF, zvuk, video, písma a kancelářské dokumenty do 20 MB se otevřou v náhledu.
- Opravy z testování v telefonu: větev sleduje commit nebo push, příkaz zastavený pomocí Ctrl-C se už nepočítá jako neúspěšný, otázka upozorní až ve chvíli, kdy jsou připravené odpovědi, a seznam pracovních prostorů vysvětlí chybějící účet iCloud nebo Mac, místo aby zůstal prázdný.
- Hlasové ovládání odpovídá stručněji: už neopakuje ani nepotvrzuje, co jste řekli, a u promptu jmenuje jen vlákno, kam jde. Odpovídá v jazyce, kterým mluvíte, jinak v jazyce aplikace, a diktát se přepisuje v jazyce aplikace.

## CI
- Stav CI pracovního prostoru na Macu i telefonu počítá jen nejnovější běh každého workflow, takže starší selhání, které pozdější běh opravil, se už nezobrazuje jako selhané.
