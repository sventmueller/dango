## Linux-server
- En Linux-server tilbyder nu iPhone alt, hvad en Mac gør, også mens din Mac er slukket: Git-status, diffs, commit og push, gennemse, få vist, oprette og gemme filer, CI-kørsler med deres logs, genstart og rettelse, alle agenter installeret på værten i stedet for tre faste, og Software Factory.
- iPhone giver dig besked, når en agent på en Linux-server er færdig, en arbejdsordre venter på dig, eller en pipeline er mislykkedes, og beder dig der om en agents tilladelser.
- Git, CI og Software Factory på en Linux-server bruger værtens egne loginoplysninger (gh, glab eller miljøvariabler); intet hentes fra din Mac.
- Software Factory på en Linux-server kører sine kontroller og agenternes kommandoer i en bubblewrap-sandbox. Uden en fungerende bubblewrap forbliver den slået fra, og iPhone fortæller hvorfor.
- På Linux 6.12 og nyere blokerer sandboxen også forbindelser til abstrakte sockets og signaler til processer uden for den og holder loginfiler skjult, som først oprettes efter starten.

## iPhone
- Arbejdsområder på en Linux-server vises ikke længere to gange, mens din Mac har dem åbne.
