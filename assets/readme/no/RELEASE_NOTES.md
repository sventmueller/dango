## Software Factory
- «Ny arbeidsordre…» åpner en utkastfane i stedet for et lite ark. Du beskriver målet i det samme skrivefeltet som i KI-fanen, med Markdown, og kan dra inn eller lime inn filer, bilder og tekst; appen tar vare på kopier av dem sammen med arbeidsordren og sjekker tekstvedlegg for hemmeligheter før den starter.
- Velg forløpet selv: med «Med planlegging» skriver en planlegger spesifikasjonen først, «Direkte» begynner å bygge med en gang.
- Med planlegging kan planleggeren stille deg spørsmål som du svarer på i fanen, eller dele et stort mål opp i to til åtte delordrer. Du kan slå dem sammen, droppe dem eller kommentere dem før de opprettes; en delordre som avhenger av en annen, venter til den er tatt over, og starter så på den nye tilstanden.
- Arbeidsordrefanen viser hva som skjer nå: runden, tiden, kostnaden og de siste verktøykallene. Spørsmål fra byggeren viser teksten sin med et svarfelt, forespørsler om tillatelse viser kommandoen med «Tillat» og «Avslå».
- Du går gjennom diffen i selve fanen: godta eller forkast hver blokk, merk filer som sett, og se kontrollørens funn ved siden av blokken de gjelder.
- Testrapporten har to nivåer: kriteriene, de beståtte kontrollpunktene og kostnaden først, alt annet under «Detaljer».
- Et prosjekt uten bekreftede kontrollkommandoer starter med et oppsett som finner dem, lar deg velge hva som kopieres med, og gjør en prøvekjøring i en egen worktree; bare en grønn prøvekjøring bekrefter oppsettet.
- Tydeligere navn: «Testrapport», «Kontrollpunkter», «Tillatte stier» og «Hjelper». Den tomme oversikten forklarer de fire trinnene i en arbeidsordre.

## KI-fane
- I Claude-faner flyttes en underagent eller skallkommando som kjører lenger enn 10 sekunder til bakgrunnen, så samtalen fortsetter mens den arbeider.
- Lenken til bakgrunnsarbeidet vises bare i Claude-faner, de eneste der den gjør noe.
- En Codex-kommando som sandkassen avviser, vises nå som et eget kommandokort, også når Codex kjørte den fra et skript.
- Med et Claude-abonnement viser en tømt samtale ikke lenger kostnader i dollar.

## Arbeidsområder
- Velkomstfanen i et arbeidsområde er prosjektets startside: navn, sti, branch, endrede filer og CI-status, «Kom i gang» med ny KI-tråd, terminal, Åpne raskt og arbeidsordre, og «Fortsett» med mappens nyeste agentøkter.
- Vinduet vises etter et halvt sekund ved oppstart, også med mange arbeidsområder: arbeidsområdene utenfor skjermen kommer tilbake rett etterpå.
- Markeringen i arbeidsområdelisten forblir grå når listen har tastaturfokus.

## Redigering
- Innebygde tips fra rust-analyzer vises så snart den har lastet prosjektet, uten at du må rulle eller skrive først.
