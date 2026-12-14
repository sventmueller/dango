## Editor
- Text napísaný počas ukladania súboru sa po páde už nemôže stratiť: kópia na obnovenie sa odstráni až vtedy, keď je dokument naozaj uložený, a staršia úloha kopírovania nemôže vymazať novšiu kópiu ani vrátiť odstránenú.
- Ukladanie sa vždy skončí: keď je disk vyťažený alebo nedostupný, Dango to obmedzený čas skúša znova bez zamrznutia, potom vám povie prečo a ponechá neuložené zmeny v editore, namiesto aby sa zasekol alebo hlásil úspech.
- Otváranie a ukladanie súborov má prednosť pred náhľadmi a údržbou na pozadí, takže pomalý náhľad Markdownu ani vyťažený priečinok už nezdržujú ⌘S; nastavenia a rozloženia okien sa pri vyťaženom disku už nezapisujú v hlavnom vlákne.
- Prejsť na definíciu, Nájsť použitia a zoznam symbolov pripravujú výsledky mimo hlavného vlákna, každý riadok vyhľadajú priamo namiesto opätovného čítania súboru a ignorujú odpovede, ktoré prídu po tom, ako ste písali alebo prepli tab.
- Po prijatí návrhu predpovede sa nahradí len zmenená časť dokumentu a kontrola tajných údajov pred odoslaním textu externému poskytovateľovi sa teraz týka presne odosielaného textu, aj keď sa súbor znova otvorí s iným obsahom.

## Agenti
- Pripájanie súborov k správe ich už nečíta v hlavnom vlákne; veľké súbory a výňatky riadkov sa čítajú len v potrebnom rozsahu a prílohy si zachovajú poradie bez ohľadu na to, ako dlho ktorá trvá.
- Kľúče API sa čítajú z kľúčenky až pri použití, namiesto aby zostávali v pamäti počas celej relácie, potom sa z pamäte vymažú a nedostanú sa do diagnostického výstupu.
- Dango sleduje, koľko pamäte zaberajú jeho terminály, editory, priebehy agentov a obrázky, a pri nedostatku pamäte uvoľní dáta tabov, ktoré istý čas neboli vidieť, bez toho, aby sa dotkol histórie, scrollbacku, výberov alebo neuloženého textu.

## Bezpečnosť
- Dôvera v projekt teraz sleduje priečinok, na ktorý odkaz ukazuje: odkaz presunutý do iného priečinka sa skontroluje znova a nečitateľný súbor dôvery zablokuje zmeny, namiesto aby bol prepísaný.

## Dango Server
- Požiadavky na agentov vždy dostanú odpoveď: neúspešné spustenie, pád počas požiadavky alebo stratené spojenie ukončia čakajúce požiadavky so zrozumiteľným dôvodom, prácu prevezme nový proces a žiadny príkaz neprebehne dvakrát; front má obmedzenú veľkosť a vždy v ňom zostáva miesto na zastavenie relácie.

## iPhone
- Vlákno sa počíta ako pracujúce, kým bežia jeho agenti na pozadí, aj keď jeho vlastná odpoveď už skončila.
- Spustenia a joby CI, ktoré boli preskočené, zrušené alebo skončili bez výsledku, sa zobrazujú ako také sivou farbou namiesto ako úspešné a preskočený job uvádza, že nemá log, namiesto aby tvrdil, že repozitár neexistuje.
- Koncepty Software Factory možno na iPhone zobraziť, upraviť, spustiť a zahodiť; otvorený tab konceptu prevezme úpravy z iPhonu a iPhone sa pripojí k reštartovanému serveru namiesto k zastaranému.
