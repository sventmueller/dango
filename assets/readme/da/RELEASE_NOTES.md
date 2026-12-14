## Editor
- Prettier ændrer kun din tekst, når det har læst hele arkivet og svaret fuldstændigt; ellers forbliver teksten, som den var, og Dango fortæller dig hvorfor. Formateringen beregnes i baggrunden og anvendes som ét fortryd-trin, og det, du skriver i mellemtiden, bliver aldrig overskrevet.
- Formatering af et stort arkiv og fortrydelse af en omdøbning på tværs af arkiver bruger meget mindre hukommelse: Et arkiv på 6 MB kræver på sit højeste omkring en tredjedel mindre under formatering.
- Diagnoser, semantiske farver og dispositionen holder trit med skrivningen i begyndelsen af et stort arkiv uden at flytte hver markering en ad gangen.
- Erstat i projekt og sprogserveres ændringer på tværs af arkiver slår deres arkiver op uden for hovedtråden og kontrollerer igen, før de anvendes, at hvert arkiv er uændret og dets mappe stadig betroet, så du kan blive ved med at skrive, og ikke-gemte ændringer bevares.

## Agenter og terminaler
- Mens en agent streamer, en terminal skriver output, og diagnoser ankommer, går dine tastetryk og klik først; opdateringerne i baggrunden venter højst nogle få frames og kommer stadig videre.
- Lukkede editorer, AI-faner og terminaler frigiver straks deres hukommelse, og agenters tidslinjer og terminalens kopitilstand gemmer ikke længere en ekstra kopi af det, de viser.

## Docker, Git og Prettier
- Output, der er afkortet eller større end sin grænse, tæller som en fejl i stedet for en delvis succes, og et program, der holder sit output åbent, stoppes ved sin frist.

## Indstillinger
- En ændret indstilling træder i kraft, så snart den er gemt; mislykkes det at gemme, bliver den hidtidige værdi overalt.

## Dango Server
- Beskeder mellem Dango og serveren samt terminaloutput er begrænset efter størrelse og ikke kun efter antal, så en langsom forbindelse ikke kan fylde hukommelsen, og stop af en session kommer altid igennem.
- For hver slags anmodning er det udtrykkeligt bestemt, om den må komme over netværket.

## iPhone
- Tilladelsesanmodninger fra Claude-sessioner kan besvares på iPhone med alle kortets muligheder, f.eks. at tillade en kommando for hele sessionen, også før agenten har navngivet sin session.
