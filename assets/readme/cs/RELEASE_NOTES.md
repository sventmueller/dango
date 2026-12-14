## Editor
- Prettier změní váš text jen tehdy, když přečetl celý soubor a odpověděl úplně; jinak text zůstane, jak byl, a Dango vám řekne proč. Formátování se počítá na pozadí a použije se jako jeden krok, který lze odvolat, a co mezitím napíšete, se nikdy nepřepíše.
- Formátování velkého souboru a odvolání přejmenování napříč soubory zabírají mnohem méně paměti: formátování souboru o velikosti 6 MB potřebuje ve špičce zhruba o třetinu méně.
- Diagnostika, sémantické barvy a osnova drží krok s psaním na začátku velkého souboru, aniž by posouvaly každou značku zvlášť.
- Nahrazení v projektu a změny jazykových serverů napříč soubory vyhledávají své soubory mimo hlavní vlákno a před použitím znovu ověří, že se žádný soubor nezměnil a jeho složce stále důvěřujete, takže můžete dál psát a neuložené změny zůstanou zachovány.

## Agenti a terminály
- Zatímco agent streamuje, terminál vypisuje a přicházejí diagnostiky, mají vaše psaní a kliknutí přednost; aktualizace na pozadí čekají nejvýše několik snímků a stále postupují.
- Zavřené editory, panely AI a terminály uvolní svou paměť okamžitě a průběhy agentů a režim kopírování terminálu už neuchovávají druhou kopii toho, co zobrazují.

## Docker, Git a Prettier
- Zkrácený výstup nebo výstup větší než jeho limit se počítá jako chyba místo částečného úspěchu a program, který nechává svůj výstup otevřený, se po uplynutí své lhůty ukončí.

## Nastavení
- Změněné nastavení platí, jakmile je uloženo; pokud se uložení nezdaří, zůstane všude předchozí hodnota.

## Dango Server
- Zprávy mezi Dangem a serverem a výstup terminálů jsou omezeny nejen počtem, ale i velikostí, takže pomalé připojení nemůže zaplnit paměť, a ukončení relace vždy projde.
- Pro každý druh požadavku je výslovně určeno, zda smí přijít přes síť.

## iPhone
- Na žádosti o povolení z relací Claude lze odpovědět z iPhonu kteroukoli možností, kterou karta nabízí, například povolit příkaz pro celou relaci, a to i dříve, než agent svou relaci pojmenuje.
