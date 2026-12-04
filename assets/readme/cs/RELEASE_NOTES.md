## Software Factory
- „Nová zakázka…“ otevře panel s konceptem místo malého listu. Cíl popíšete ve stejném vstupním poli jako v panelu AI, s Markdownem, a můžete do něj přetáhnout nebo vložit soubory, obrázky a text; aplikace si jejich kopie uloží u zakázky a před spuštěním zkontroluje, zda textové přílohy neobsahují tajné údaje.
- Postup si zvolíte sami: u „S plánováním“ napíše plánovač nejprve specifikaci, „Přímo“ začne hned stavět.
- S plánováním vám plánovač může klást otázky, na které odpovíte v panelu, nebo rozdělit velký cíl na dvě až osm dílčích zakázek. Před jejich vytvořením je můžete sloučit, vyřadit nebo okomentovat; dílčí zakázka, která závisí na jiné, počká, až bude ta převzata, a pak začne na novém stavu.
- Panel zakázky ukazuje, co se právě děje: kolo, čas, náklady a poslední volání nástrojů. Otázky stavitele se zobrazí se svým textem a polem pro odpověď, žádosti o oprávnění ukazují příkaz s „Povolit“ a „Zamítnout“.
- Diff kontrolujete přímo v panelu: každý blok přijmete nebo zahodíte, soubory označíte jako prohlédnuté a zjištění recenzenta vidíte vedle jejich bloku.
- Kontrolní zpráva má dvě úrovně: nejprve kritéria, splněné kontroly a náklady, vše ostatní pod „Podrobnosti“.
- Projekt bez potvrzených kontrolních příkazů začíná přípravou, která je rozpozná, nechá vás zvolit, co se kopíruje s sebou, a provede zkušební běh ve vlastním worktree; přípravu potvrdí jen zelený zkušební běh.
- Jasnější názvy: „Kontrolní zpráva“, „Kontroly“, „Povolené cesty“ a „Pomocník“. Prázdný přehled vysvětluje čtyři kroky zakázky.

## Panel AI
- V panelech Claude se subagent nebo příkaz shellu, který běží déle než 10 sekund, přesune na pozadí, takže konverzace pokračuje, zatímco pracuje.
- Odkaz na práci na pozadí se zobrazuje jen v panelech Claude, jediných, kde něco dělá.
- Příkaz Codexu, který sandbox odmítne, se nyní zobrazí jako samostatná karta příkazu, i když ho Codex spustil ze skriptu.
- S předplatným Claude už vymazaná konverzace neukazuje náklady v dolarech.

## Pracovní prostory
- Uvítací panel pracovního prostoru je úvodní stránkou projektu: jeho název, cesta, větev, změněné soubory a stav CI, „Začínáme“ s novým vláknem AI, terminálem, Rychle otevřít a zakázkou a „Pokračovat“ s posledními relacemi agentů ve složce.
- Okno se při spuštění zobrazí po půl sekundě, i s mnoha pracovními prostory: pracovní prostory mimo obrazovku se vrátí hned potom.
- Výběr v seznamu pracovních prostorů zůstává šedý, když má seznam fokus klávesnice.

## Editor
- Vložené nápovědy rust-analyzeru se zobrazí, jakmile načte projekt, bez předchozího posouvání nebo psaní.
