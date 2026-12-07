## Editor
- Shift-Tab zmenší odsadenie dotknutých riadkov o jednu úroveň, zachová výber celých riadkov a dá sa odvolať jedným krokom, rovnako ako Tab; prázdne riadky vo výbere zostanú, ako sú, takže Shift-Tab vráti Tab.
- Enter odsadí riadok za slovami, ktoré otvárajú blok, a slová, ktoré blok uzatvárajú, sa vrátia na hĺbku jeho začiatku; v Pythone sa riadok za `return`, `pass`, `raise`, `break` alebo `continue` vráti o jednu úroveň.
- CSS, SCSS a Less sa zafarbia úplne: selektory, vlastnosti, hodnoty, jednotky a at-pravidlá ako `@font-face`. Lua preberá farby od svojho jazykového servera tam, kde ho nezafarbí žiadny lexer.
- Formátovanie jazykovým serverom alebo Prettierom projektu nechá kurzor a výber na znakoch, ktoré nemení, a zachová zalomenie riadka na konci súboru; „Formátovať dokument“ a „Premenovať“ sa ponúkajú len tam, kde to server alebo Prettier vie.
- Súbor sa otvorí s kurzorom na začiatku; súbor v kódovaní Latin-1 uvedie, prečo sa otvára len na čítanie; lišta súboru zmeneného alebo vymazaného mimo Dango má tlačidlá stále pri pravom okraji.
- Písanie na viacerých kurzoroch sa odvoláva rovnako ako písanie na jednom, dvojitá medzera sa v kóde už nemení na bodku a ⌥⇧F naformátuje dokument namiesto napísania „Ï“.
- Blame na konci riadka sa zobrazí, hneď ako tam kurzor príde, nie až po úprave riadka, a v režime s obmedzeniami sa farby syntaxe zobrazia okamžite.
- Náhľad Markdownu zobrazí po „Prejsť na definíciu“ celý dokument, nie iba jeho nadpis.

## Jazykové servery
- Popisy pri podržaní ukazovateľa zobrazujú kód, nadpisy, zvýraznenie a znaky HTML ako také, bez spätných apostrofov, hviezdičiek či `&lt;`; kliknutie na slovo pod otvoreným popisom umiestni kurzor a popis zmizne, keď odvolanie zmení jeho text.
- Chybové hlásenie sa zobrazí, keď ukazovateľ spočinie na probléme, nie až keď naň preskočíte.
- Nápoveda k signatúre sa otvorí, keď dopĺňanie nechá kurzor vnútri volania, nasleduje kurzor, keď vložená nápoveda pred ním zmení šírku, zobrazuje svoju dokumentáciu ako formátovaný text, stíha, aj keď píšete rýchlejšie, ako server odpovedá, a funguje v Jave.
- Zoznamy dopĺňania sa zatvoria, keď sa kurzor presunie inam, a súbor s dvoma servermi, napríklad CSS s Emmetom, zobrazí položky druhého servera, keď prvý žiadne nemá. Dopĺňanie v Lua vkladá zátvorky a zástupné symboly a Lua zobrazuje vložené nápovedy.
- Rýchle opravy vynechávajú refaktorovania, ktoré server vypína; opravy servera CSS sa použijú; premenovanie s gopls a clangd zasiahne aj súbory, ktoré nemá otvorené žiadny editor, a to aj druhýkrát.
- „Rýchlo otvoriť“ nájde symboly s `#`, kým beží server niektorého editora, prejde na `file:line`, nájde súbory, ktoré Git sleduje, hoci ich pokrýva pravidlo ignorovania, a otvorí vybraný symbol s označeným názvom; „Späť“ po „Prejsť na definíciu“ do novootvoreného súboru urobí jeden krok.
- Stavový riadok ponúkne inštaláciu chýbajúceho hlavného servera pre HTML a CSS namiesto druhého.

## Spúšťanie, testovanie a ladenie
- Výstup testov z go test a nextest sa číta ako text a „Výstup behu testov“ sa otvorí na začiatku; test, ktorý používateľ zastaví, sa už nepočíta ako neúspešný.
- „Nájsť testy“ s nextest vypíše testy; priečinok bez testovacieho nástroja alebo s nástrojom, ktorý nevie vypisovať (Python bez pytest), namiesto prázdneho panela uvedie prečo; po samotnom vypísaní panel hlási „Zatiaľ neboli spustené žiadne testy“.
- „Ladiť test“ zostaví testovací program Rustu z vlastného balíka testu a pri neúspešnom teste v Pythone zastaví raz, nie znova pri ukončení pytest.
- Ladiaci program sa pri aktuálnych toolchainoch zastaví pri panike Rustu, zobrazí výstup programov v Go, oddeľuje správy adaptéra od výstupu programu a reaguje aj pri 200 000 riadkoch výstupu.
- Dve premenné s rovnakým názvom sa zobrazia každá vo vlastnom riadku; chýbajúci ladiaci adaptér pomenuje jazyk; zmenený `launch.json` sa v ponuke zobrazí okamžite a vybraná konfigurácia je viditeľná vo svojej ponuke.
- Ikona testu na okraji už nie je orezaná a kliknutie na ňu spustí test namiesto nastavenia bodu prerušenia.

## Agenti
- Panel agentov hlási „Zatiaľ žiadna relácia“ a ponúka jej spustenie, kým priečinok žiadnu nemá.
- Po pretočení späť sa jeden súbor uvádza ako „Obnovený 1 súbor“, konverzácia sa pod „Pokračovať“ zobrazí raz, chyba OpenCode sa zobrazí raz a pretočený tab Codex alebo OpenCode sa po reštarte vráti so svojím vlastným agentom.
- Relácia Claude, v ktorej pokračujete, zachová vlastný čas každej položky; premenovaná relácia Claude a archivovaný, no otvorený AI tab sa po reštartoch vrátia; neúspešné spustenie Claude zobrazí svoju chybu raz.
- Vstupné pole AI po prepnutí tabu prevezme aktuálny výber editora a chyba OpenCode už neponúka prihlásenie do Claude.
- V tabe Claude otvorí /mcp prekrytie MCP a samotné /config otvorí nastavenia; dlhé názvy v prekrytiach agentov sa zalomia namiesto orezania.

## Software Factory
- Lišta staníc zákazky je taká široká ako jej stanice, počíta „Prijatie“ ako dosiahnuté, hneď ako je zákazka prijatá, a jej „pred 9 min“ počíta ďalej, aj keď nebeží žiadna zákazka.
- Formulár „Nová zákazka“ sa zmestí do okna bez jeho rozšírenia, sivou ukazuje, čo ešte chýba, kým niečo nezadáte, a jeho prázdne pole „Kontrolný príkaz“ si ponechá, čo napíšete.
- Tlačidlá rebríčka sú aktívne len tam, kde niečo urobia, a potvrdzovacie tlačidlo prípravy vyzerá ako hlavné až vtedy, keď niečo urobí.

## Súbory, taby a okná
- Panel Súbory hlási „Priečinok sa nenašiel“, keď sa otvorený priečinok premenuje alebo vymaže, a znova ho vypíše, keď je späť; priečinok bez práva na čítanie to oznámi; dvojité kliknutie ponechá súbor v jeho vlastnom tabe.
- Kliknutia na lištu tabov trafia tab pod ukazovateľom aj po reštarte s obnovenými pracovnými priestormi alebo po otvorení súboru do pracovného priestoru na pozadí a taby si zachovajú ikony; tab na pozadí zobrazuje neuložené zmeny.
- Nový tab cez „+“ sa otvorí tam, kde okno práve stojí; „Zlúčiť všetky okná“ zlúči každé okno s jeho obsahom; ⌘W zatvorí nastavenia a okno registra ACP.
- Pracovné priestory obnovené pri spustení zachovajú poradie tabov a vrátia taby s obrázkami, PDF a kresbami; otázka dôvery pracovného priestoru na pozadí počká, kým sa dostane do popredia.
- Nahradenie v projekte zasiahne aj súbory, ktorých obnovený tab sa ešte nezobrazil, a paleta príkazov sa v aktuálnom tabe otvorí pred postranným panelom a inšpektorom.

## Terminál a Git
- „⋯ skryté riadky: 3“ zbaleného bloku sa po kliknutí rozbalí a lišta príkazového bloku už nezakrýva príkaz.
- Po odmietnutom prepnutí vetvy zobrazí panel Git aktuálnu vetvu; odvolanie správy commitu, ktorú napísala AI, odstráni aj jej poznámku.

## Nastavenia
- Ceny a rozpočty sa zobrazujú s desatinnou čiarkou tam, kde ju vaše miestne nastavenie používa; otvorené okno nastavení okamžite zobrazí zmeny urobené na inom Macu, v ponukách alebo v postrannom paneli.
- „Uložené pravidlá Claude“ zobrazujú stĺpec „Platí pre“ celý.

## Aplikácia
- Opätovné otvorenie Dango hneď po ukončení ho spustí namiesto zobrazenia okna, ktoré okamžite zmizne; ukončenie už nehlási koniec pripojenia vzdialeného pracovného priestoru a dialóg pre neuložené zmeny pomenuje jediný súbor a ponúkne „Uložiť“.
- Keď priečinku udelíte dôveru, stavový riadok už nehlási, že návrhy fungujú len v dôveryhodných priečinkoch.
- Dialóg pripojenia k vzdialenému počítaču uvádza, že Git, testy, kontajnery a ladiaci program pobežia na serveri, keď to povolíte, a panel Kontajnery udržiava vek kontajnera aktuálny.
- Anglické texty píšu „…“ bez medzery pred ním, ako macOS, a v jazykoch písaných sprava doľava ukazujú šípky stromu súborov a vyhľadávania správnym smerom.
- JSON sa číta pomocou serde_json 1.0.157, ktorý opravuje dve zverejnené zraniteľnosti pri spracovaní nedôveryhodného vstupu.
