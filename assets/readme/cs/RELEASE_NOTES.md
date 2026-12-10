## Nastavení
- Okno nastavení je uspořádané jako to v macOS: stránky v bočním panelu s jejich symboly, název stránky jako titulek okna a každá stránka v oddílech ze zaoblených rámečků, vlevo název řádku, vpravo jeho přepínač nebo ovládací prvek a pod ním šedě vysvětlení. Stránka „Obecné“ je rozdělená na okna, velikosti písma, editor, prohlížeč a synchronizaci.

## Pracovní prostory a Git
- Git má na panelu aktivit vlastní symbol, dvě větve, které se slučují, s počtem změn v rohu.
- Seznam pracovních prostorů je klidnější: každý řádek ukazuje název nad složkou, kterou jste zvolili, a tím, co na vás čeká, bez symbolu složky.

## Agenti
- Povolení Codexu zůstávají u vás: Codex 0.175 předává povolení některých relací OpenAI vlastnímu agentovi recenzentovi, pokud se mu neřekne jinak, a proto Dango nyní vždy žádá, aby chodila k vám.
- Ve vlákně Clauda lze s Claude Code 2.1.341 opět pokračovat pod jiným účtem; tato verze jinak odmítá obnovit relaci, kterou zahájil jiný účet.
- Nabídka účtů opět ukazuje svůj první nadpis a účty se obejdou bez jiskry agenta; seskupují je nadpisy.

## Opraveno
- Přepnutí pracovního prostoru mohlo okno zanechat ve stavu, kdy se přestalo vykreslovat a odmítalo každé upozornění, včetně potvrzení ukončení, když AppKit při přeskupování panelů vyvolal chybu. Přepnutí se nyní vždy dokončí a okno znovu získá své panely.
- Všechny závislosti jsou aktualizované na nejnovější verzi.
