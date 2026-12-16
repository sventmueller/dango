## Pracovní prostory na serverech
- Každý pracovní prostor teď žije na právě jednom serveru, na serveru tvého Macu nebo na linuxovém hostiteli, a každý klient zobrazuje seznam tohoto serveru: připoj aplikaci pro Mac nebo aplikaci pro iPhone k serveru a jeho pracovní prostory tam jsou, aniž bys je přidával znovu.
- Aplikace pro Mac i aplikace pro iPhone vytvářejí a odstraňují pracovní prostory na serveru. Odstranění nikdy nesmaže jeho složku; pokud v něm ještě běží terminály nebo agenti, Dango je vyjmenuje a zeptá se, než je zastaví.
- Přidání serveru a vytvoření pracovního prostoru jsou teď samostatné kroky, takže server může začít prázdný. Na iPhonu si nový pracovní prostor vybere složku v domovské složce serveru, může vytvořit novou a před tím, než jí bude důvěřovat, požádá o Face ID nebo tvůj kód.
- Na Linuxu dělá totéž z příkazového řádku `ide-server workspace list|add|remove|rename|trust`.
- Stávající pracovní prostory, důvěryhodné složky a rozvržení oken se při prvním spuštění převezmou.
- Vzdálený pracovní prostor v postranním panelu místo přepínače připojení ukazuje svou adresu jako `ssh://account:folder`, oranžově při odpojení a červeně při selhání připojení; Znovu připojit, Odpojit a Upravit připojení jsou v jeho kontextové nabídce.

## iPhone
- PDF, obrázky, dokumenty Office a další soubory, které iPhone zobrazuje v náhledu, se znovu otevírají u pracovních prostorů na serveru, na který iPhone dosáhne přímo; dříve přicházely jen přes iCloud, který linuxový server nepoužívá.

## Agenti
- Po každém kole vlastního agenta Dango ukazuje panel AI „Změněné soubory: N · Revidovat“: každou změnu si ponech nebo zahoď, zahození vrať zpět a část uprav přímo na místě dvojitým kliknutím.
- Agent Dango už nemůže zapisovat do `.git` ani číst uložené přihlašovací údaje, ani když má udělena všechna povolení, a odmítá příkazy, které by smazaly tvou domovskou složku, projekt nebo disk.
- Příkaz shellu od agenta Dango může pro ten jediný příkaz požádat o přístup k síti nebo další zapisovatelné složky; povolíš to jednou, pro vlákno, nebo vůbec.
- Agent Dango upravuje spolehlivěji: několik náhrad v jednom kroku, tolerantní porovnání odsazení a jasná chyba, když se soubor od jeho přečtení změnil. Také najde definice a odkazy, přejmenuje symboly a použije akce kódu přes jazykové servery.
- Ověřeno s Claude Code 2.1.348 a Codex 0.178.0.

## Editor
- Okraj ukazuje změny připravené a nepřipravené k commitu ve dvou odstínech a jeho bublina změnu připraví, zruší její přípravu nebo ji obnoví.
- Nové podokno „Problémy“ shromažďuje diagnostiku jazykových serverů a chyby nalezené ve výstupu terminálu, po souborech, s filtrováním podle závažnosti a zdroje.
- Výskyty symbolu pod kurzorem se zvýrazňují, čtení a zápisy ve dvou odstínech, a nad definicemi se zobrazují Code Lens.
- Přejmenování souboru ve stromu souborů aktualizuje importy, které na něj odkazují, pokud to jazykový server podporuje.
- Zkopíruj odkaz na aktuální řádek nebo na commit pro GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps a sourcehut.
- Režim Vim zná funkce, třídy, komentáře a odsazení jako textové objekty.
- Vlastní úlohy s proměnnými z `tasks.json` v projektu nebo pro všechny projekty, s „Spustit úlohu…“ a „Znovu spustit poslední úlohu“; `.vscode/tasks.json` lze importovat.
- Ladicí program mění proměnné, když je program pozastavený, a doplňuje vstup ve své konzoli, pokud to adaptér podporuje.

## Git
- Push, pull a fetch se v listu zeptají na heslo nebo přístupovou frázi, když ji Git potřebuje, a mohou si heslo pro HTTPS uložit do Klíčenky.
- Když se změnilo méně než 500 souborů, Git čte stav jen těchto souborů, takže velké repozitáře zůstávají svižné.

## Projekty
- V důvěryhodných složkách Dango načítá prostředí z `direnv` (`.envrc`) a `mise` (`mise.toml`) pro terminály, úlohy a jazykové servery.
- Když není nainstalovaný žádný vhodný Node, Dango nabídne stažení ověřené verze LTS pro jazykové servery JavaScriptu a TypeScriptu a pro ladicí program.

## Spolehlivost
- Dango pozná, když se zasekne nebo neočekávaně skončí, zaznamená to do svého logu a při dalším spuštění nabídne hlášení; vše zůstává na tvém Macu.
- Ukončení už nečeká za chybovou zprávou o pracovním prostoru, která se objeví, zatímco se Dango ukončuje.
- Vrácení přejmenování napříč několika soubory hned po něm vrátí i soubory, které nejsou otevřené.
- Terminál už nepřestane kreslit, když se několik oken ve stejném okamžiku zeptá na své písmo.
- Přejmenované příkazy ve tvých vlastních klávesových zkratkách se převezmou automaticky.
- Po otevření souboru dvojklikem ve stromu souborů se další kliknutí už neztratí: panely PDF, dokumentů Word a archivů se opět zavřou prvním kliknutím na tlačítko zavření.
