## Software Factory
- „Nová zákazka…“ otvorí tab s konceptom namiesto malého hárku. Cieľ opíšete v tom istom poli na písanie ako v AI tabe, s Markdownom, a môžete doň pretiahnuť alebo vložiť súbory, obrázky a text; aplikácia si ich kópie uchová so zákazkou a pred spustením skontroluje textové prílohy na tajomstvá.
- Postup si zvolíte sami: pri „S plánovaním“ najprv plánovač napíše špecifikáciu, „Priamo“ začne hneď stavať.
- S plánovaním vám plánovač môže klásť otázky, na ktoré odpoviete v tabe, alebo rozdeliť veľký cieľ na dve až osem čiastkových zákaziek. Pred ich vytvorením ich môžete zlúčiť, vyradiť alebo okomentovať; čiastková zákazka, ktorá závisí od inej, čaká, kým tá nebude prevzatá, a potom začne na novom stave.
- Tab zákazky ukazuje, čo sa práve deje: kolo, čas, náklady a posledné volania nástrojov. Otázky staviteľa ukazujú svoj text s poľom na odpoveď, žiadosti o povolenie ukazujú príkaz s „Povoliť“ a „Zamietnuť“.
- Diff skontrolujete priamo v tabe: každý úsek prijmete alebo zahodíte, súbory označíte ako zobrazené a zistenia recenzenta vidíte vedľa ich úseku.
- Kontrolná správa má dve úrovne: najprv kritériá, úspešné kontroly a náklady, všetko ostatné pod „Podrobnosti“.
- Projekt bez potvrdených kontrolných príkazov začína prípravou, ktorá ich zistí, nechá vás vybrať, čo sa kopíruje so sebou, a spustí skúšobné spustenie vo vlastnom worktree; prípravu potvrdí iba úspešné skúšobné spustenie.
- Zrozumiteľnejšie názvy: „Kontrolná správa“, „Kontroly“, „Povolené cesty“ a „Pomocník“. Prázdny prehľad vysvetľuje štyri kroky zákazky.

## AI tab
- V taboch Claude sa subagent alebo príkaz shellu, ktorý beží dlhšie ako 10 sekúnd, presunie na pozadie, takže konverzácia pokračuje, kým pracuje.
- Odkaz na prácu na pozadí sa zobrazuje iba v taboch Claude, jediných, kde niečo robí.
- Príkaz Codexu, ktorý sandbox odmietne, sa teraz zobrazí ako samostatná karta príkazu, aj keď ho Codex spustil zo skriptu.
- S predplatným Claude už vymazaná konverzácia nezobrazuje náklady v dolároch.

## Pracovné priestory
- Uvítací tab pracovného priestoru je úvodnou stránkou projektu: jeho názov, cesta, vetva, zmenené súbory a stav CI, „Začíname“ s novým AI vláknom, terminálom, „Rýchlo otvoriť…“ a zákazkou a „Pokračovať“ s najnovšími reláciami agentov priečinka.
- Pri spustení sa okno zobrazí po pol sekunde, aj s mnohými pracovnými priestormi: pracovné priestory mimo obrazovky sa vrátia hneď potom.
- Výber v zozname pracovných priestorov zostane sivý, keď má zoznam fokus klávesnice.

## Editor
- Vložené nápovedy rust-analyzeru sa zobrazia hneď, ako načíta projekt, bez toho, aby ste najprv museli rolovať alebo písať.
