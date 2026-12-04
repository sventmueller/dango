## Software Factory
- “Ny arbejdsordre…” åbner en kladdefane i stedet for et lille ark. Du beskriver målet i samme inputfelt som i AI-fanen, med Markdown, og kan trække eller indsætte filer, billeder og tekst; appen gemmer kopier af dem sammen med arbejdsordren og tjekker tekstvedhæftninger for hemmeligheder, før den starter.
- Vælg selv forløbet: Med “Med planlægning” skriver en planlægger først specifikationen, “Direkte” begynder at bygge med det samme.
- Med planlægning kan planlæggeren stille dig spørgsmål, som du besvarer i fanen, eller dele et stort mål op i to til otte delordrer. Du kan slå dem sammen, droppe dem eller kommentere dem, før de oprettes; en delordre, der afhænger af en anden, venter, til den er overført, og starter så på den nye tilstand.
- Arbejdsordrefanen viser, hvad der sker lige nu: runden, tiden, omkostningerne og de seneste værktøjskald. Spørgsmål fra builderen vises med deres tekst og et svarfelt, anmodninger om tilladelse viser kommandoen med “Tillad” og “Afvis”.
- Du gennemgår diffen direkte i fanen: accepter eller kassér hver blok, markér filer som gennemset, og se reviewerens fund ved siden af deres blok.
- Testrapporten har to niveauer: først kriterierne, de beståede kontroller og omkostningerne, alt andet under “Detaljer”.
- Et projekt uden bekræftede kontrolkommandoer starter med en opsætning, der finder dem, lader dig vælge, hvad der kopieres med, og laver en prøvekørsel i sit eget worktree; kun en grøn prøvekørsel bekræfter opsætningen.
- Tydeligere navne: “Testrapport”, “Kontroller”, “Tilladte stier” og “Hjælper”. Den tomme oversigt forklarer de fire trin i en arbejdsordre.

## AI-fane
- I Claude-faner flytter en subagent eller en shell-kommando, der kører længere end 10 sekunder, i baggrunden, så samtalen fortsætter, mens den arbejder.
- Linket til arbejdet i baggrunden vises kun i Claude-faner, de eneste, hvor det gør noget.
- En Codex-kommando, som sandboxen afviser, vises nu som sit eget kommandokort, også når Codex kørte den fra et script.
- Med et Claude-abonnement viser en ryddet samtale ikke længere omkostninger i dollar.

## Arbejdsområder
- Velkomstfanen i et arbejdsområde er projektets startside: navn, sti, branch, ændrede filer og CI-status, “Kom i gang” med ny AI-tråd, terminal, Åbn hurtigt og arbejdsordre, og “Fortsæt” med mappens seneste agentsessioner.
- Vinduet vises efter et halvt sekund ved start, også med mange arbejdsområder: arbejdsområderne uden for skærmen kommer tilbage lige efter.
- Markeringen i listen over arbejdsområder forbliver grå, når listen har tastaturfokus.

## Editor
- Inlay-tips fra rust-analyzer vises, så snart den har indlæst projektet, uden at du først skal rulle eller skrive.
