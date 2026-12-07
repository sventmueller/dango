## Editor
- Shift-Tab ubere řádkům, kterých se dotkne, jednu úroveň odsazení, zachová výběr celých řádků a je jediným krokem zpět, stejně jako Tab; prázdné řádky ve výběru zůstanou, jak jsou, takže Shift-Tab vrátí Tab.
- Enter odsadí za slovy, která otevírají blok, a slova, která ho uzavírají, se vrátí na hloubku jeho začátku; v Pythonu se řádek za `return`, `pass`, `raise`, `break` nebo `continue` vrátí o jednu úroveň.
- CSS, SCSS a Less jsou obarvené celé: selektory, vlastnosti, hodnoty, jednotky a at-pravidla jako `@font-face`. Lua přebírá barvy od svého jazykového serveru tam, kde ho nebarví žádný lexer.
- Formátování jazykovým serverem nebo Prettierem projektu nechá kurzor a výběr na znacích, které nemění, a zachová zalomení řádku na konci souboru; „Formátovat dokument“ a „Přejmenovat“ se nabízejí jen tam, kde to server nebo Prettier umí.
- Soubor se otevře s kurzorem na začátku; soubor v kódování Latin-1 uvede, proč se otevírá jen pro čtení; lišta souboru změněného nebo smazaného mimo Dango drží svá tlačítka u pravého okraje.
- Psaní na více kurzorech se vrací zpět stejně jako psaní na jednom, dvojitá mezera v kódu se už nemění v tečku a ⌥⇧F formátuje dokument, místo aby napsal „Ï“.
- Blame na konci řádku se zobrazí, jakmile tam kurzor dojde, ne až po úpravě řádku, a v omezeném režimu se barvy syntaxe zobrazí hned.
- Náhled Markdownu po „Přejít na definici“ zobrazí celý dokument, nejen jeho nadpis.

## Jazykové servery
- Popisky při najetí ukazatelem zobrazují kód, nadpisy, zvýraznění a znaky HTML jako takové, bez zpětných apostrofů, hvězdiček nebo `&lt;`; kliknutí na slovo pod otevřeným popiskem umístí kurzor a popisek zmizí, když krok zpět změní jeho text.
- Chybová zpráva se zobrazí, když ukazatel spočine na problému, ne až když na něj přeskočíte.
- Nápověda k signatuře se otevře, když doplnění nechá kurzor uvnitř volání, sleduje kurzor, když vložená nápověda před ním změní šířku, zobrazuje svou dokumentaci jako formátovaný text, stíhá, i když píšete rychleji, než server odpovídá, a funguje v Javě.
- Seznamy doplňování se zavřou, když se kurzor přesune jinam, a soubor se dvěma servery, například CSS s Emmetem, vypíše položky druhého serveru, když první žádné nemá. Doplňování v Lua vkládá závorky a zástupné symboly a Lua zobrazuje vložené nápovědy.
- Rychlé opravy vynechávají refaktorování, která server vypíná; opravy serveru CSS se použijí; přejmenování přes gopls a clangd zasáhne i soubory, které žádný editor nemá otevřené, i podruhé.
- „Rychle otevřít“ najde symboly s `#`, zatímco běží server editoru, přejde na `file:line`, najde soubory, které Git sleduje, přestože je pokrývá pravidlo ignorování, a otevře vybraný symbol s označeným názvem; „Zpět“ po „Přejít na definici“ do nově otevřeného souboru udělá jediný krok.
- Stavový řádek nabízí k instalaci chybějící hlavní server pro HTML a CSS místo druhého.

## Spouštění, testy a ladění
- Výstup z go test a nextest se čte jako text a „Výstup běhu testů“ se otevře na začátku; test, který uživatel zastaví, se už nepočítá jako neúspěšný.
- „Najít testy“ s nextest vypíše testy; složka bez testovacího nástroje nebo s nástrojem, který neumí vypisovat (Python bez pytest), řekne proč, místo aby ukázala prázdné podokno; po samotném vypsání podokno hlásí „Zatím nebyly spuštěny žádné testy“.
- „Ladit test“ sestaví testovací program Rustu z balíčku, do kterého test patří, a neúspěšný test v Pythonu zastaví jednou, ne znovu při ukončení pytest.
- Ladicí program se zastaví na panic v Rustu se současnými toolchainy, zobrazí výstup programů v Go, drží zprávy adaptéru odděleně od výstupu programu a zůstává svižný i při 200 000 řádcích výstupu.
- Dvě proměnné stejného názvu se zobrazí každá na vlastním řádku; chybějící ladicí adaptér uvede jazyk; změněný `launch.json` se hned objeví v nabídce a vybraná konfigurace je vidět v její nabídce.
- Ikona testu v okraji už není oříznutá a kliknutí na ni spustí test, místo aby nastavilo zarážku.

## Agenti
- Podokno agentů hlásí „Zatím žádná relace“ a nabízí jednu spustit, dokud složka žádnou nemá.
- Po přetočení zpět se jediný soubor oznámí jako „Obnoven 1 soubor“, konverzace se pod „Pokračovat“ zobrazí jednou, chyba OpenCode se zobrazí jednou a přetočený panel Codex nebo OpenCode se po restartu vrátí se svým vlastním agentem.
- Relace Claude, na kterou navážete, zachová u každé položky její vlastní čas; přejmenovaná relace Claude a archivovaný, ale otevřený panel AI se po restartech vrátí; neúspěšné spuštění Claude zobrazí svou chybu jednou.
- Vstupní pole AI po přepnutí panelu převezme aktuální výběr editoru a chyba OpenCode už nenabízí přihlášení ke Claude.
- V panelu Claude otevře /mcp přehled MCP a samotné /config otevře nastavení; dlouhé názvy v přehledech agentů se zalamují, místo aby se ořízly.

## Software Factory
- Lišta stanic zakázky je tak široká jako její stanice, počítá „Přijetí“ jako dosažené, jakmile je zakázka přijata, a její „před 9 min“ počítá dál, i když žádná zakázka neběží.
- Formulář „Nová zakázka“ se vejde do okna, aniž by ho rozšířil, šedě ukazuje, co ještě chybí, dokud něco nezadáte, a jeho prázdné pole „Kontrolní příkaz“ zachová, co napíšete.
- Tlačítka žebříčku jsou aktivní jen tam, kde něco dělají, a potvrzovací tlačítko přípravy vypadá jako hlavní akce až tehdy, když něco dělá.

## Soubory, panely a okna
- Podokno Soubory hlásí „Složka nebyla nalezena“, když je otevřená složka přejmenována nebo smazána, a znovu ji vypíše, jakmile je zpět; složka bez práva ke čtení to oznámí; dvojité kliknutí ponechá soubor v jeho vlastním panelu.
- Kliknutí na lištu panelů zasáhne panel pod ukazatelem i po restartu s obnovenými pracovními prostory nebo po otevření souboru do pracovního prostoru na pozadí a panely si ponechají své ikony; panel na pozadí ukazuje neuložené změny.
- Nový panel přes „+“ se otevře tam, kde okno právě stojí; „Sloučit všechna okna“ sloučí každé okno i s jeho obsahem; ⌘W zavře nastavení a okno registru ACP.
- Pracovní prostory obnovené při spuštění si zachovají pořadí panelů a vrátí panely s obrázky, PDF a kresbami; dotaz na důvěru pracovního prostoru na pozadí počká, až se dostane dopředu.
- Nahrazení v projektu zasáhne i soubory, jejichž obnovený panel ještě nebyl zobrazen, a paleta příkazů se v aktuálním panelu otevře před bočním panelem a inspektorem.

## Terminál a Git
- „⋯ skryté řádky: 3“ sbaleného bloku se rozbalí kliknutím a lišta příkazového bloku už nezakrývá příkaz.
- Po odmítnutém přepnutí větve ukazuje podokno Git aktuální větev; vrácení commitové zprávy napsané AI odstraní i její poznámku.

## Nastavení
- Ceny a rozpočty se zobrazují s desetinnou čárkou tam, kde ji vaše oblastní nastavení používá; otevřené okno nastavení hned ukáže změny provedené na jiném Macu, v nabídkách nebo v bočním panelu.
- „Uložená pravidla Claude“ zobrazuje sloupec „Platí pro“ celý.

## Aplikace
- Když Dango znovu otevřete hned po ukončení, spustí se, místo aby ukázalo okno, které hned zmizí; ukončení už nehlásí konec připojení vzdáleného pracovního prostoru a dialog s neuloženými změnami jmenuje jediný soubor a nabízí „Uložit“.
- Poté, co složce začnete důvěřovat, stavový řádek už neříká, že návrhy běží jen v důvěryhodných složkách.
- Dialog vzdáleného připojení uvádí, že Git, testy, kontejnery a ladicí program běží na serveru, jakmile to povolíte, a podokno Kontejnery udržuje stáří kontejneru aktuální.
- Anglické texty píšou „…“ bez mezery před ním, jak to dělá macOS, a v jazycích psaných zprava doleva ukazují šipky stromu souborů a hledání správným směrem.
- JSON se čte pomocí serde_json 1.0.157, který opravuje dvě zveřejněné zranitelnosti při parsování nedůvěryhodného vstupu.
