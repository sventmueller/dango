## Editor
- Paleta príkazov (⇧⌘P) zobrazí každý príkaz z lišty s ponukami s jeho klávesovou skratkou a cestou v ponuke a vykoná ho rovnako ako ponuka.
- „Rozšíriť výber“ (⌃⇧⌘→) a „Zúžiť výber“ (⌃⇧⌘←) krok za krokom rozširujú výber na okolitý kód a znova ho zužujú. Zbaľovanie, osnova, navigačná cesta a pevné posúvanie teraz fungujú aj bez jazykového servera pre Rust, Go, TypeScript, JavaScript, Python a JSON.
- S viacerými kurzormi sa akcent napísaný mŕtvym klávesom alebo vybraný z ponuky podržaného klávesu vloží pri každom kurzore a kurzor pridaný vyššie alebo nižšie skončí tam, kam by ho poslala šípka, aj vedľa emoji a na zalomených riadkoch.
- Súbory s veľkosťou 20 MB a viac a súbory s riadkom dlhším ako 10 000 znakov, napríklad minifikované bundly, sa otvoria len na čítanie, bez farieb, zbaľovania a jazykového servera, s upozornením nad textom.
- Písanie vo veľmi veľkých súboroch je rýchlejšie: v súbore s veľkosťou 10 MB sa každý kláves zobrazí približne do 11 ms.
- TypeScript a JavaScript zobrazujú vložené nápovedy pre názvy a typy parametrov.
- Build tagy Go nastavené ako `goBuildTags` v súbore `.dango/settings.json` projektu sa dostanú ku gopls, takže súbory s podmienkami zostavenia dostanú svoje chyby a dopĺňanie.

## Zmeny zvonka
- Git checkout alebo agent, ktorý mení veľa súborov naraz, už aplikáciu nezdržiava.
- Otvorené súbory v priečinkoch, ktoré zoznam súborov nikdy nerozbalil, sledujú zmenu na disku okamžite, nie až keď sa Dango dostane do popredia.
- Editor bez neuložených zmien si ponechá kurzor, riadok na hornom okraji obrazovky aj históriu odvolávania, keď agent prepíše jeho súbor.
- Premenovanie naprieč viacerými súbormi sa jedným ⌘Z vráti vo všetkých, aj v súboroch, ktoré nezobrazuje žiadny editor, pokiaľ sa medzitým žiadny z nich nezmenil.

## Panel s nástrojmi
- Tlačidlo vetvy má pevnú šírku, takže prepnutie vetvy už nespôsobí trhanie panela s nástrojmi; dlhé názvy vetiev sa skracujú.
