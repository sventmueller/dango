## Editor
- Shift-Tab rykker de berørte linjene ett nivå ut, beholder en markering av hele linjer og er ett enkelt angretrinn, som Tab; tomme linjer i en markering forblir som de er, slik at Shift-Tab opphever Tab.
- Enter rykker inn etter ordene som åpner en blokk, og ordene som lukker en, går tilbake til dybden der den startet; i Python går linjen etter `return`, `pass`, `raise`, `break` eller `continue` ett nivå tilbake.
- CSS, SCSS og Less fargelegges fullt ut: selektorer, egenskaper, verdier, enheter og at-regler som `@font-face`. Lua får fargene sine fra språktjeneren der ingen lexer fargelegger det.
- Formatering med en språktjener eller prosjektets Prettier holder markøren og markeringen på tegnene den ikke endrer, og beholder linjeskiftet på slutten av filen; «Formater dokument» og «Endre navn» tilbys bare der en tjener eller Prettier kan utføre dem.
- En fil åpnes med markøren i starten; en Latin-1-fil sier hvorfor den åpnes skrivebeskyttet; feltet for en fil som er endret eller slettet utenfor Dango, holder knappene sine ved høyre kant.
- Skriving med flere markører angres slik skriving med én blir det, et dobbelt mellomrom i kode blir ikke lenger til punktum, og ⌥⇧F formaterer dokumentet i stedet for å skrive «Ï».
- Blame på slutten av linjen vises så snart markøren kommer dit, ikke først når linjen redigeres, og i begrenset modus vises syntaksfargene med en gang.
- Markdown-forhåndsvisningen viser hele dokumentet etter «Gå til definisjon», ikke bare overskriften.

## Språktjenere
- Hover-tekster viser kode, overskrifter, utheving og HTML-tegn som det de er, uten backticks, stjerner eller `&lt;`; et klikk på ordet under en åpen hover plasserer markøren, og en hover forsvinner når angring endrer teksten.
- Feilmeldingen vises når pekeren hviler på problemet, ikke bare når du hopper dit.
- Signaturhjelpen åpnes etter at en fullføring lar markøren stå inne i et kall, følger markøren når et innebygd tips foran den endrer bredde, viser dokumentasjonen som formatert tekst, holder følge når du skriver raskere enn tjeneren svarer, og fungerer i Java.
- Fullføringslister lukkes når markøren flytter seg et annet sted, og en fil med to tjenere, som CSS med Emmet, viser oppføringene til den andre tjeneren når den første ikke har noen. Lua-fullføringer setter inn parentesene og plassholderne sine, og Lua viser innebygde tips.
- Hurtigrettinger utelater refaktoreringene tjeneren slår av; CSS-tjenerens rettinger tas i bruk; navneendring med gopls og clangd når filer som ingen editor har åpne, også andre gang.
- «Åpne raskt» finner symboler med `#` mens tjeneren til en editor kjører, går til `file:line`, finner filene Git sporer selv om en ignoreringsregel dekker dem, og åpner et valgt symbol med navnet markert; «Tilbake» etter «Gå til definisjon» inn i en nyåpnet fil tar ett steg.
- Statuslinjen tilbyr å installere den manglende hovedtjeneren for HTML og CSS i stedet for en ekstra.

## Kjøre, teste og feilsøke
- Testutdata fra go test og nextest kan leses som tekst, og «Utdata fra testkjøringen» åpnes i starten; en test brukeren stopper, teller ikke lenger som mislykket.
- «Finn tester» med nextest lister testene; en mappe uten testverktøy, eller en der verktøyet ikke kan liste (Python uten pytest), sier hvorfor i stedet for å vise et tomt panel; etter bare listing sier panelet «Ingen tester kjørt ennå».
- «Feilsøk test» bygger Rust-testprogrammet for testens egen pakke og stopper en mislykket Python-test én gang, ikke igjen når pytest avslutter.
- Feilsøkeren stopper ved en Rust-panic med gjeldende verktøykjeder, viser utdataene fra Go-programmer, holder meldinger fra adapteren adskilt fra programutdataene og fortsetter å svare med 200 000 linjer utdata.
- To variabler med samme navn vises hver på sin egen rad; en manglende feilsøkingsadapter nevner språket; en endret `launch.json` vises i menyen med en gang, og den valgte konfigurasjonen vises i menyen sin.
- Testsymbolet i margen blir ikke lenger kuttet av, og et klikk på det kjører testen i stedet for å sette et brytepunkt.

## Agenter
- Agentpanelet sier «Ingen økter ennå» og tilbyr en måte å starte en på så lenge en mappe ikke har noen.
- Etter tilbakespoling omtales én enkelt fil som «1 fil gjenopprettet», en samtale vises én gang under «Fortsett», en OpenCode-feil vises én gang, og en tilbakespolt Codex- eller OpenCode-fane kommer tilbake etter en omstart med sin egen agent.
- En gjenopptatt Claude-økt beholder hver oppførings egen tid; en omdøpt Claude-økt og en arkivert, men åpen KI-fane kommer tilbake etter omstarter; en mislykket start av Claude viser feilen én gang.
- KI-inndatafeltet tar over editorens gjeldende markering etter et fanebytte, og en OpenCode-feil tilbyr ikke lenger å logge på Claude.
- I en Claude-fane åpner /mcp MCP-overlegget og en /config uten noe mer åpner innstillingene; lange navn i agentenes overlegg brytes i stedet for å kuttes av.

## Software Factory
- Stasjonsstripen for en arbeidsordre er så bred som stasjonene sine, regner «Aksept» som nådd så snart arbeidsordren er akseptert, og dens «for 9 min siden» fortsetter å telle mens ingen arbeidsordre kjører.
- Skjemaet «Ny arbeidsordre» passer i vinduet uten å gjøre det bredere, viser i grått det som fortsatt mangler til du skriver inn noe, og det tomme feltet «Kontrollkommando» beholder det du skriver.
- Knappene i rangeringen er bare aktive der de gjør noe, og bekreftknappen for oppsettet ser først ut som hovedhandlingen når den gjør noe.

## Filer, faner og vinduer
- Filer-panelet sier «Fant ikke mappen» når den åpne mappen får nytt navn eller slettes, og viser den igjen så snart den er tilbake; en mappe uten lesetilgang sier det; et dobbeltklikk holder en fil i sin egen fane.
- Klikk på fanelinjen treffer fanen under pekeren etter en omstart med gjenopprettede arbeidsområder eller etter at en fil er åpnet i et arbeidsområde i bakgrunnen, og faner beholder symbolene sine; en fane i bakgrunnen viser ulagrede endringer.
- En ny fane fra «+» åpnes der vinduet står nå; «Slå sammen alle vinduer» slår sammen hvert vindu med innholdet; ⌘W lukker innstillingene og vinduet for ACP-registeret.
- Arbeidsområder som gjenopprettes ved oppstart, beholder rekkefølgen på fanene og henter tilbake bilde-, PDF- og tegnefaner; tillitsspørsmålet for et arbeidsområde i bakgrunnen venter til det kommer frem.
- Erstatt i prosjektet når filer der den gjenopprettede fanen ikke er vist ennå, og kommandopaletten åpnes foran sidepanelet og inspektøren i gjeldende fane.

## Terminal og Git
- «⋯ skjulte linjer: 3» i en sammenbrettet blokk utvides med et klikk, og feltet til en kommandoblokk dekker ikke lenger kommandoen.
- Etter et avvist bytte av branch viser Git-panelet gjeldende branch; angring av en commit-melding skrevet av KI fjerner også merknaden.

## Innstillinger
- Priser og budsjetter vises med desimalkomma der regionen din skriver det; det åpne innstillingsvinduet viser endringer gjort på en annen Mac, i menyene eller i sidepanelet med en gang.
- «Claudes lagrede regler» viser kolonnen «Gjelder» i sin helhet.

## App
- Når du åpner Dango igjen rett etter at du har avsluttet det, starter det i stedet for å vise et vindu som forsvinner med en gang; avslutning melder ikke lenger at forbindelsen til et eksternt arbeidsområde er brutt, og dialogen for ulagrede endringer nevner en enkelt fil ved navn og sier «Lagre».
- Etter at du har stolt på en mappe, sier ikke statuslinjen lenger at forslag bare kjører i klarerte mapper.
- Dialogen for ekstern tilkobling sier at Git, tester, containere og feilsøkeren kjører på tjeneren så snart du tillater det, og Containere-panelet holder alderen til en container oppdatert.
- Engelske tekster skriver «…» uten mellomrom foran, slik macOS gjør, og i språk som skrives fra høyre mot venstre, peker pilene i filtreet og søket riktig vei.
- JSON leses med serde_json 1.0.157, som retter to publiserte sårbarheter ved tolking av upålitelige inndata.
