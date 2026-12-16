## Arbeidsområder på tjenere
- Hvert arbeidsområde ligger nå på nøyaktig én tjener, Macens egen eller en Linux-vert, og hver klient viser listen til den tjeneren: koble Mac-appen eller iPhone-appen til en tjener, så er arbeidsområdene der, uten at du legger dem til på nytt.
- Både Mac-appen og iPhone-appen oppretter og fjerner arbeidsområder på en tjener. Å fjerne et arbeidsområde sletter aldri mappen; hvis terminaler eller agenter fortsatt kjører i det, navngir Dango dem og spør før de stoppes.
- Å legge til en tjener og å opprette et arbeidsområde er nå separate trinn, så en tjener kan starte tom. På iPhone velger et nytt arbeidsområde en mappe i tjenerens hjemmemappe, kan opprette en ny, og ber om Face ID eller koden din før det stoler på den.
- På Linux gjør `ide-server workspace list|add|remove|rename|trust` det samme fra kommandolinjen.
- Eksisterende arbeidsområder, klarerte mapper og vindusoppsett blir med over ved første oppstart.
- I sidepanelet viser et eksternt arbeidsområde adressen sin som `ssh://account:folder` i stedet for tilkoblingsbryteren, oransje mens det er frakoblet og rødt når tilkoblingen mislyktes; Koble til på nytt, Koble fra og Rediger tilkobling ligger i snarveimenyen.

## iPhone
- PDF-er, bilder, Office-dokumenter og andre filer som iPhone forhåndsviser, åpnes igjen for arbeidsområder på en tjener som iPhone når direkte; før kom de bare via iCloud, som en Linux-tjener ikke bruker.

## Agenter
- Etter hver runde fra Dangos innebygde agent viser KI-fanen «N filer endret · Gjennomgå»: behold eller forkast hver endring, angre en forkasting, og rediger en del direkte med et dobbeltklikk.
- Dangos agent kan ikke lenger skrive i `.git` eller lese lagret påloggingsinformasjon, selv ikke når alle tillatelser er gitt, og den avviser kommandoer som ville slette hjemmemappen din, prosjektet eller disken.
- En skallkommando fra Dangos agent kan be om nettverkstilgang eller ekstra skrivbare mapper for akkurat den kommandoen; du tillater det én gang, for tråden, eller ikke i det hele tatt.
- Dangos agent redigerer mer pålitelig: flere erstatninger i ett trinn, tolerant samsvar av innrykk, og en tydelig feil når filen er endret siden den leste den. Den finner også definisjoner og referanser, gir symboler nye navn og bruker kodehandlinger gjennom språktjenerne.
- Kontrollert mot Claude Code 2.1.348 og Codex 0.178.0.

## Redigering
- Margen viser stagede og ikke-stagede endringer i to nyanser, og popoveren dens stager, unstager eller gjenoppretter en endring.
- Et nytt Problemer-panel samler diagnosene fra språktjenerne og feilene som finnes i terminalutdata, per fil, filtrerbart etter alvorlighetsgrad og kilde.
- Forekomster av symbolet under markøren utheves, lesinger og skrivinger i to nyanser, og code lenses vises over definisjoner.
- Når du gir en fil nytt navn i filtreet, oppdateres importene som viser til den, der språktjeneren støtter det.
- Kopier en lenke til gjeldende linje eller til en commit for GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps og sourcehut.
- Vim-modus kjenner funksjoner, klasser, kommentarer og innrykk som tekstobjekter.
- Egne oppgaver med variabler fra `tasks.json` i prosjektet eller for alle prosjekter, med Kjør oppgave og Kjør siste oppgave på nytt; `.vscode/tasks.json` kan importeres.
- Feilsøkeren endrer variabler mens den er pauset og fullfører inndata i konsollen sin, der adapteren støtter det.

## Git
- Push, pull og fetch ber om et passord eller en passfrase i et ark når Git trenger det, og kan beholde et HTTPS-passord i nøkkelringen.
- Når færre enn 500 filer er endret, leser Git bare statusen til de filene, noe som holder store repositoryer responsive.

## Prosjekter
- I klarerte mapper laster Dango inn miljøet fra `direnv` (`.envrc`) og `mise` (`mise.toml`) for terminaler, oppgaver og språktjenere.
- Når ingen passende Node er installert, tilbyr Dango å laste ned en verifisert LTS-versjon for språktjenerne for JavaScript og TypeScript og feilsøkeren.

## Pålitelighet
- Dango merker når det henger eller avsluttet uventet, registrerer det i loggen sin og tilbyr en rapport ved neste oppstart; alt blir på Macen din.
- Avslutting venter ikke lenger bak en feilmelding om et arbeidsområde som dukker opp mens Dango avslutter.
- Å angre en navneendring på tvers av flere filer rett etterpå tilbakestiller også filene som ikke er åpne.
- Terminalen slutter ikke lenger å tegne når flere vinduer ber om skriften sin i samme øyeblikk.
- Kommandoer som har fått nytt navn i dine egne tastaturbindinger, blir med over automatisk.
- Etter at en fil er åpnet med et dobbeltklikk i filtreet, går ikke det neste klikket tapt lenger: faner med PDF-er, Word-dokumenter og arkiver lukkes igjen med det første klikket på lukkeknappen.
