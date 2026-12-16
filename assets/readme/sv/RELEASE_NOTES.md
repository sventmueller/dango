## Arbetsytor på servrar
- Varje arbetsyta finns nu på exakt en server, din Macs egen eller en Linuxvärd, och varje klient visar den serverns lista: anslut Mac-appen eller iPhone-appen till en server så finns dess arbetsytor där, utan att du behöver lägga till dem igen.
- Både Mac-appen och iPhone-appen skapar och tar bort arbetsytor på en server. Att ta bort en arbetsyta raderar aldrig dess mapp; om terminaler eller agenter fortfarande körs i den namnger Dango dem och frågar innan de stoppas.
- Att lägga till en server och att skapa en arbetsyta är nu separata steg, så en server kan börja tom. På iPhone väljer en ny arbetsyta en mapp i serverns hemmapp, kan skapa en ny och ber om Face ID eller din kod innan den litar på den.
- På Linux gör `ide-server workspace list|add|remove|rename|trust` samma sak från kommandoraden.
- Befintliga arbetsytor, betrodda mappar och fönsterlayouter förs över vid första starten.
- I sidofältet visar en fjärrarbetsyta sin adress som `ssh://account:folder` i stället för anslutningsreglaget, orange medan den är frånkopplad och röd när anslutningen misslyckades; Anslut igen, Koppla från och Redigera anslutning finns i dess kontextmeny.

## iPhone
- PDF:er, bilder, Office-dokument och andra filer som iPhone förhandsvisar öppnas igen för arbetsytor på en server som iPhone når direkt; tidigare kom de bara via iCloud, som en Linuxserver inte använder.

## Agenter
- Efter varje tur av Dangos egen agent visar AI-fliken ”N filer ändrade · Granska”: behåll eller förkasta varje ändring, ångra en förkastning och redigera en del på plats med ett dubbelklick.
- Dangos agent kan inte längre skriva i `.git` eller läsa sparade inloggningsuppgifter, inte ens när alla behörigheter är beviljade, och den vägrar kommandon som skulle radera din hemmapp, projektet eller disken.
- Ett skalkommando från Dangos agent kan be om nätverksåtkomst eller extra skrivbara mappar för just det kommandot; du tillåter det en gång, för tråden eller inte alls.
- Dangos agent redigerar mer tillförlitligt: flera ersättningar i ett steg, tolerant matchning av indrag och ett tydligt fel när filen har ändrats sedan den lästes. Den hittar också definitioner och referenser, byter namn på symboler och tillämpar kodåtgärder via språkservrarna.
- Kontrollerad mot Claude Code 2.1.348 och Codex 0.178.0.

## Redigerare
- Marginalen visar stageade och ostageade ändringar i två nyanser, och dess popover stagear, unstagear eller återställer en ändring.
- En ny Problem-panel samlar språkservrarnas diagnostik och felen som hittats i terminalutdata, per fil, filtrerbart efter allvarlighetsgrad och källa.
- Förekomster av symbolen under markören markeras, läsningar och skrivningar i två nyanser, och code lens visas ovanför definitioner.
- Att byta namn på en fil i filträdet uppdaterar de importer som refererar till den, där språkservern stöder det.
- Kopiera en länk till den aktuella raden eller till en commit för GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps och sourcehut.
- Vim-läget känner till funktioner, klasser, kommentarer och indrag som textobjekt.
- Egna uppgifter med variabler från `tasks.json` i projektet eller för alla projekt, med Kör uppgift och Kör senaste uppgift igen; `.vscode/tasks.json` kan importeras.
- Felsökaren ändrar variabler medan den är pausad och kompletterar inmatning i sin konsol, där adaptern stöder det.

## Git
- Push, pull och fetch ber om ett lösenord eller en lösenfras i ett ark när Git behöver det och kan spara ett HTTPS-lösenord i nyckelringen.
- När färre än 500 filer har ändrats läser Git status för bara de filerna, vilket gör att stora repon förblir responsiva.

## Projekt
- I betrodda mappar läser Dango in miljön från `direnv` (`.envrc`) och `mise` (`mise.toml`) för terminaler, uppgifter och språkservrar.
- När ingen lämplig Node är installerad erbjuder Dango att hämta en verifierad LTS-version för språkservrarna för JavaScript och TypeScript och för felsökaren.

## Tillförlitlighet
- Dango märker när den hänger sig eller har avslutats oväntat, skriver det i sin logg och erbjuder en rapport vid nästa start; allt stannar på din Mac.
- Att avsluta väntar inte längre bakom ett felmeddelande om en arbetsyta som dyker upp medan Dango avslutas.
- Att ångra ett namnbyte i flera filer direkt efteråt återställer även filerna som inte är öppna.
- Terminalen slutar inte längre rita när flera fönster frågar efter sitt typsnitt i samma ögonblick.
- Omdöpta kommandon i dina egna kortkommandon förs över automatiskt.
- När en fil har öppnats med ett dubbelklick i filträdet går nästa klick inte längre förlorat: flikar med PDF:er, Word-dokument och arkiv stängs igen med första klicket på stängningsknappen.
