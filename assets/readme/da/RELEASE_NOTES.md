## Arbejdsområder på servere
- Hvert arbejdsområde ligger nu på præcis én server, din Macs egen eller en Linux-vært, og hver klient viser den servers liste: Forbind Mac-appen eller iPhone-appen til en server, så er dens arbejdsområder der, uden at du skal tilføje dem igen.
- Både Mac-appen og iPhone-appen opretter og fjerner arbejdsområder på en server. At fjerne et sletter aldrig dets mappe; kører der stadig terminaler eller agenter i det, nævner Dango dem og spørger, før det stopper dem.
- At tilføje en server og at oprette et arbejdsområde er nu separate trin, så en server kan starte tom. På iPhonen vælger et nyt arbejdsområde en mappe i serverens hjemmemappe, kan oprette en ny og beder om Face ID eller din kode, før det stoler på den.
- På Linux gør `ide-server workspace list|add|remove|rename|trust` det samme fra kommandolinjen.
- Eksisterende arbejdsområder, betroede mapper og vindueslayout følger med ved første start.
- I indholdsoversigten viser et fjernarbejdsområde sin adresse som `ssh://account:folder` i stedet for forbindelseskontakten, orange mens det er afbrudt og rød, når forbindelsen mislykkedes; Opret forbindelse igen, Afbryd og Rediger forbindelse findes i dets genvejsmenu.

## iPhone
- PDF'er, billeder, Office-dokumenter og andre arkiver, som iPhonen viser eksempler på, åbner igen for arbejdsområder på en server, som iPhonen når direkte; før kom de kun via iCloud, som en Linux-server ikke bruger.

## Agenter
- Efter hver runde af Dangos egen agent viser AI-fanen “N arkiver ændret · Review”: Behold eller kassér hver ændring, fortryd en kassering, og rediger en del på stedet med et dobbeltklik.
- Dangos agent kan ikke længere skrive i `.git` eller læse gemte loginoplysninger, heller ikke med alle tilladelser givet, og den afviser kommandoer, der ville slette din hjemmemappe, projektet eller disken.
- En shell-kommando fra Dangos agent kan bede om netværksadgang eller ekstra skrivbare mapper til netop den kommando; du tillader det én gang, for tråden eller slet ikke.
- Dangos agent redigerer mere pålideligt: flere erstatninger i ét trin, tolerant matchning af indrykning og en tydelig fejl, når arkivet er ændret, siden den læste det. Den finder også definitioner og referencer, omdøber symboler og anvender kodehandlinger via sprogserverne.
- Afprøvet med Claude Code 2.1.348 og Codex 0.178.0.

## Editor
- Margenen viser stagede og ikke-stagede ændringer i to nuancer, og dens popover stager, unstager eller gendanner en ændring.
- Et nyt “Problemer”-panel samler sprogservernes diagnoser og fejl fundet i terminaloutput, pr. arkiv, og kan filtreres efter alvorlighed og kilde.
- Forekomster af symbolet under markøren fremhæves, læsninger og skrivninger i to nuancer, og Code Lens vises over definitioner.
- Når et arkiv omdøbes i arkivtræet, opdateres de imports, der henviser til det, hvor sprogserveren understøtter det.
- Kopiér et link til den aktuelle linje eller til et commit til GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps og sourcehut.
- Vim-tilstand kender funktioner, klasser, kommentarer og indrykning som tekstobjekter.
- Egne opgaver med variabler fra `tasks.json` i projektet eller for alle projekter, med “Kør opgave…” og “Kør seneste opgave igen”; `.vscode/tasks.json` kan importeres.
- Debuggeren ændrer variabler, mens programmet er standset, og fuldfører input i sin konsol, hvor adapteren understøtter det.

## Git
- Push, pull og fetch beder om en adgangskode eller adgangsfrase i et ark, når Git har brug for en, og kan gemme en HTTPS-adgangskode i nøgleringen.
- Når færre end 500 arkiver er ændret, læser Git kun status for de arkiver, hvilket holder store repositories hurtige.

## Projekter
- I betroede mapper indlæser Dango miljøet fra `direnv` (`.envrc`) og `mise` (`mise.toml`) til terminaler, opgaver og sprogservere.
- Når der ikke er installeret en passende Node, tilbyder Dango at hente en verificeret LTS-version til sprogserverne for JavaScript og TypeScript og til debuggeren.

## Pålidelighed
- Dango opdager, når det hænger eller blev afsluttet uventet, skriver det i sin log og tilbyder en rapport ved næste start; alt bliver på din Mac.
- Afslutning venter ikke længere bag en fejlmeddelelse om et arbejdsområde, der dukker op, mens Dango afslutter.
- Fortryder du en omdøbning på tværs af flere arkiver lige efter, gendannes også de arkiver, der ikke er åbne.
- Terminalen holder ikke længere op med at tegne, når flere vinduer beder om deres skrift i samme øjeblik.
- Omdøbte kommandoer i dine egne tastaturgenveje følger automatisk med.
- Når et arkiv er åbnet med et dobbeltklik i arkivtræet, går det næste klik ikke længere tabt: faner med PDF’er, Word-dokumenter og arkiver lukkes igen med det første klik på lukkeknappen.
