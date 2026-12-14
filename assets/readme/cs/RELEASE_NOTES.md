## Editor
- Text napsaný během ukládání souboru se po pádu už nemůže ztratit: záložní kopie pro obnovení se odstraní až ve chvíli, kdy je dokument opravdu uložený, a starší úloha kopírování nemůže smazat novější kopii ani vrátit odstraněnou.
- Ukládání vždy skončí: když je disk vytížený nebo nedostupný, Dango to po omezenou dobu zkouší znovu, aniž by zamrzl, potom vám řekne proč a ponechá neuložené změny v editoru, místo aby se zasekl nebo hlásil úspěch.
- Otevírání a ukládání souborů má přednost před náhledy a údržbou na pozadí, takže pomalý náhled Markdownu nebo vytížená složka už nezdržují ⌘S; nastavení a rozvržení oken se při vytíženém disku už nezapisují v hlavním vlákně.
- Přejít na definici, Hledat použití a seznam symbolů připravují výsledky mimo hlavní vlákno, každý řádek vyhledají přímo, místo aby soubor četly znovu, a ignorují odpovědi, které dorazí poté, co jste psali nebo přepnuli panel.
- Po přijetí návrhu předpovědi se nahradí jen změněná část dokumentu a kontrola tajných údajů před odesláním textu externímu poskytovateli se nyní týká přesně odesílaného textu, i když se soubor znovu otevře s jiným obsahem.

## Agenti
- Připojení souborů ke zprávě je už nečte v hlavním vlákně; velké soubory a výňatky řádků se čtou jen v nutném rozsahu a přílohy si zachovají pořadí bez ohledu na to, jak dlouho která trvá.
- Klíče API se čtou z Klíčenky až při použití, místo aby zůstávaly v paměti po celou relaci, potom se z paměti vymažou a do diagnostického výstupu se nedostanou.
- Dango sleduje, kolik paměti zabírají jeho terminály, editory, průběhy agentů a obrázky, a při nedostatku paměti uvolní data panelů, které chvíli nebyly vidět, aniž by sáhl na historii, scrollback, výběry nebo neuložený text.

## Zabezpečení
- Důvěra v projekt nyní sleduje složku, na kterou odkaz ukazuje: odkaz přesunutý do jiné složky se zkontroluje znovu a nečitelný soubor důvěry zablokuje změny, místo aby byl přepsán.

## Dango Server
- Požadavky na agenty vždy dostanou odpověď: neúspěšné spuštění, pád během požadavku nebo ztracené spojení ukončí čekající požadavky se srozumitelným důvodem, práci převezme nový proces a žádný příkaz neproběhne dvakrát; fronta má omezenou velikost a vždy v ní zbývá místo pro zastavení relace.

## iPhone
- Vlákno se počítá jako pracující, dokud běží jeho agenti na pozadí, i když jeho vlastní odpověď už skončila.
- Běhy a joby CI, které byly přeskočeny, zrušeny nebo skončily bez výsledku, se zobrazují jako takové šedě místo jako úspěšné a přeskočený job uvádí, že nemá log, místo aby tvrdil, že repozitář neexistuje.
- Koncepty Software Factory lze na iPhonu zobrazit, upravit, spustit a zahodit; otevřený panel konceptu převezme úpravy z iPhonu a iPhone se připojí k restartovanému serveru místo k zastaralému.
