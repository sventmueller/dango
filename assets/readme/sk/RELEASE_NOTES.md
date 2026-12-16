## Pracovné priestory na serveroch
- Každý pracovný priestor sa teraz nachádza na presne jednom serveri, vlastnom serveri vášho Macu alebo hostiteľovi s Linuxom, a každý klient zobrazuje zoznam tohto servera: pripojte aplikáciu pre Mac alebo aplikáciu pre iPhone k serveru a jeho pracovné priestory sú tam bez toho, aby ste ich pridávali znova.
- Aplikácia pre Mac aj aplikácia pre iPhone vytvárajú a odstraňujú pracovné priestory na serveri. Odstránenie pracovného priestoru nikdy nevymaže jeho priečinok; ak v ňom ešte bežia terminály alebo agenti, Dango ich vymenuje a pred ich zastavením sa vás opýta.
- Pridanie servera a vytvorenie pracovného priestoru sú teraz samostatné kroky, takže server môže začať prázdny. Na iPhone si nový pracovný priestor vyberie priečinok v domovskom priečinku servera, môže vytvoriť nový a pred tým, ako mu začne dôverovať, si vyžiada Face ID alebo váš kód.
- V Linuxe robí to isté z príkazového riadka `ide-server workspace list|add|remove|rename|trust`.
- Existujúce pracovné priestory, dôveryhodné priečinky a rozloženia okien sa pri prvom spustení prenesú.
- Vzdialený pracovný priestor v bočnom paneli namiesto prepínača pripojenia zobrazuje svoju adresu ako `ssh://account:folder`, oranžovo pri odpojení a červeno pri zlyhaní pripojenia; Znova pripojiť, Odpojiť a Upraviť pripojenie sú v jeho kontextovej ponuke.

## iPhone
- PDF súbory, obrázky, dokumenty Office a ďalšie súbory, ktoré iPhone zobrazuje v náhľade, sa opäť otvárajú pre pracovné priestory na serveri, na ktorý iPhone dosiahne priamo; predtým prichádzali iba cez iCloud, ktorý server s Linuxom nepoužíva.

## Agenti
- Po každom kole vlastného agenta Danga zobrazuje AI tab „Zmenené súbory: N · Revidovať“: každú zmenu si ponechajte alebo zahoďte, zahodenie vráťte späť a časť upravte priamo na mieste dvojitým kliknutím.
- Agent Danga už nemôže zapisovať do `.git` ani čítať uložené prihlasovacie údaje, ani keď má udelené všetky povolenia, a odmieta príkazy, ktoré by vymazali váš domovský priečinok, projekt alebo disk.
- Príkaz shellu agenta Danga môže požiadať o prístup do siete alebo o ďalšie zapisovateľné priečinky pre tento jeden príkaz; povolíte to raz, pre vlákno alebo vôbec.
- Agent Danga upravuje spoľahlivejšie: viac náhrad v jednom kroku, tolerantné porovnávanie odsadenia a jasná chyba, keď sa súbor od jeho prečítania zmenil. Okrem toho cez jazykové servery nachádza definície a odkazy, premenúva symboly a aplikuje akcie kódu.
- Overené s Claude Code 2.1.348 a Codex 0.178.0.

## Editor
- Okraj zobrazuje zmeny pripravené na commit a nepripravené zmeny v dvoch odtieňoch a jeho bublina zmenu pripraví na commit, odoberie z prípravy alebo obnoví.
- Nový panel Problémy zhromažďuje diagnostiku jazykových serverov a chyby nájdené vo výstupe terminálu podľa súborov, s filtrovaním podľa závažnosti a zdroja.
- Výskyty symbolu pod kurzorom sú zvýraznené, čítania a zápisy v dvoch odtieňoch, a nad definíciami sa zobrazujú code lens.
- Premenovanie súboru v strome súborov aktualizuje importy, ktoré naň odkazujú, ak to jazykový server podporuje.
- Skopírujte odkaz na aktuálny riadok alebo na commit pre GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps a sourcehut.
- Režim Vim pozná funkcie, triedy, komentáre a odsadenie ako textové objekty.
- Vlastné úlohy s premennými z `tasks.json` v projekte alebo pre všetky projekty, s príkazmi Spustiť úlohu a Zopakovať poslednú úlohu; `.vscode/tasks.json` je možné importovať.
- Debugger počas pozastavenia mení premenné a dopĺňa vstup vo svojej konzole, ak to adaptér podporuje.

## Git
- Push, pull a fetch si vyžiadajú heslo alebo prístupovú frázu v hárku, keď ich Git potrebuje, a heslo HTTPS si môžu uchovať v kľúčenke.
- Keď sa zmenilo menej ako 500 súborov, Git číta stav iba týchto súborov, vďaka čomu veľké repozitáre zostávajú pohotové.

## Projekty
- V dôveryhodných priečinkoch Dango načíta prostredie z `direnv` (`.envrc`) a `mise` (`mise.toml`) pre terminály, úlohy a jazykové servery.
- Keď nie je nainštalovaný vhodný Node, Dango ponúkne stiahnutie overenej verzie LTS pre jazykové servery JavaScriptu a TypeScriptu a pre debugger.

## Spoľahlivosť
- Dango si všimne, keď zamrzne alebo sa neočakávane ukončí, zaznamená to do svojho logu a pri ďalšom spustení ponúkne hlásenie; všetko zostáva na vašom Macu.
- Ukončenie už nečaká za chybovým hlásením o pracovnom priestore, ktoré sa objaví počas ukončovania Danga.
- Vrátenie premenovania vo viacerých súboroch hneď po ňom vráti späť aj súbory, ktoré nie sú otvorené.
- Terminál už neprestane vykresľovať, keď si viacero okien v rovnakom okamihu vyžiada svoje písmo.
- Premenované príkazy vo vašich vlastných klávesových skratkách sa prenesú automaticky.
- Po otvorení súboru dvojklikom v strome súborov sa ďalšie kliknutie už nestratí: karty PDF, dokumentov Word a archívov sa opäť zatvoria prvým kliknutím na tlačidlo zatvorenia.
