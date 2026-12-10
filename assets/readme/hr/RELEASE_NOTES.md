## Postavke
- Prozor postavki uređen je kao onaj samog macOS-a: stranice u rubnom stupcu sa svojim simbolima, naziv stranice kao naslov prozora, a svaka stranica u odjeljcima zaobljenih okvira, s naslovom retka lijevo, njegovim prekidačem ili kontrolom desno i objašnjenjem sivo ispod. Stranica “Općenito” podijeljena je na prozore, veličine fonta, urednik, preglednik i sinkronizaciju.

## Radni prostori i Git
- Git ima vlastiti simbol u traci aktivnosti, spajanje dviju grana, s brojem promjena u kutu.
- Popis radnih prostora je mirniji: svaki redak prikazuje naziv iznad mape koju ste odabrali i onoga što vas čeka, bez simbola mape.

## Agenti
- Dozvole Codexa ostaju kod vas: ako mu se drukčije ne kaže, Codex 0.175 prepušta dozvole nekih OpenAI sesija vlastitom agentu recenzentu, pa Dango sada uvijek traži da stižu vama.
- Nit Claudea ponovno se može nastaviti pod drugim računom s Claude Code 2.1.341, koji inače odbija nastaviti sesiju koju je započeo drugi račun.
- Izbornik računa ponovno prikazuje svoj prvi naslov, a računi su bez iskre agenta; grupiraju ih naslovi.

## Ispravljeno
- Promjena radnog prostora mogla je ostaviti prozor koji se više ne iscrtava i odbija svako upozorenje, uključujući potvrdu izlaska, kad bi AppKit javio pogrešku pri ponovnom grupiranju kartica. Promjena se sada uvijek dovrši, a prozor ponovno dobiva svoje kartice.
- Sve ovisnosti ažurirane su na najnovije izdanje.
