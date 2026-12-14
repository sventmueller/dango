## Editor
- Prettier zmení váš text len vtedy, keď prečítal celý súbor a odpovedal úplne; inak text zostane taký, aký bol, a Dango vám povie prečo. Formátovanie sa počíta na pozadí a použije sa ako jeden krok, ktorý možno odvolať, a čo medzitým napíšete, sa nikdy neprepíše.
- Formátovanie veľkého súboru a odvolanie premenovania naprieč súbormi zaberajú oveľa menej pamäte: formátovanie súboru s veľkosťou 6 MB potrebuje v špičke zhruba o tretinu menej.
- Diagnostika, sémantické farby a osnova držia krok s písaním na začiatku veľkého súboru bez toho, aby posúvali každú značku osobitne.
- Nahradenie v projekte a zmeny jazykových serverov naprieč súbormi vyhľadávajú svoje súbory mimo hlavného vlákna a pred použitím znova overia, že sa žiadny súbor nezmenil a jeho priečinku stále dôverujete, takže môžete ďalej písať a neuložené zmeny zostanú zachované.

## Agenti a terminály
- Kým agent streamuje, terminál vypisuje a prichádzajú diagnostiky, majú vaše písanie a kliknutia prednosť; aktualizácie na pozadí čakajú najviac niekoľko snímok a stále postupujú.
- Zatvorené editory, AI taby a terminály uvoľnia svoju pamäť okamžite a časové osi agentov a režim kopírovania terminálu už neuchovávajú druhú kópiu toho, čo zobrazujú.

## Docker, Git a Prettier
- Skrátený výstup alebo výstup väčší ako jeho limit sa počíta ako chyba namiesto čiastočného úspechu a program, ktorý necháva svoj výstup otvorený, sa po uplynutí svojej lehoty ukončí.

## Nastavenia
- Zmenené nastavenie platí, hneď ako je uložené; ak sa uloženie nepodarí, všade zostane predchádzajúca hodnota.

## Dango Server
- Správy medzi Dangom a serverom a výstup terminálov sú obmedzené nielen počtom, ale aj veľkosťou, takže pomalé pripojenie nemôže zaplniť pamäť, a ukončenie relácie vždy prejde.
- Pre každý druh požiadavky je výslovne určené, či smie prísť cez sieť.

## iPhone
- Na žiadosti o povolenie z relácií Claude možno odpovedať z iPhonu ktoroukoľvek možnosťou, ktorú karta ponúka, napríklad povoliť príkaz pre celú reláciu, a to aj skôr, než agent svoju reláciu pomenuje.
