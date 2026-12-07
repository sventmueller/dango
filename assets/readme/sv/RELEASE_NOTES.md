## Redigerare
- Shift-Tab minskar indraget för raderna den berör med en nivå, behåller en markering av hela rader och ångras i ett enda steg, precis som Tab; tomma rader i en markering lämnas som de är, så att Shift-Tab upphäver Tab.
- Enter drar in efter orden som öppnar ett block, och orden som stänger ett block går tillbaka till djupet där det började; i Python går raden efter `return`, `pass`, `raise`, `break` eller `continue` tillbaka en nivå.
- CSS, SCSS och Less färgläggs helt: selektorer, egenskaper, värden, enheter och at-regler som `@font-face`. Lua får sina färger från sin språkserver där ingen lexer färglägger det.
- Formatering med en språkserver eller projektets Prettier behåller markören och markeringen på de tecken den inte ändrar och behåller radbrytningen i slutet av filen; ”Formatera dokument” och ”Byt namn” erbjuds bara där en server eller Prettier kan utföra dem.
- En fil öppnas med markören i början; en Latin-1-fil talar om varför den öppnas skrivskyddad; fältet för en fil som ändrats eller raderats utanför Dango behåller sina knappar vid högerkanten.
- Skrivning vid flera markörer ångras som skrivning vid en, ett dubbelt blanksteg i kod blir inte längre en punkt, och ⌥⇧F formaterar dokumentet i stället för att skriva ”Ï”.
- Blame i slutet av raden visas så snart markören kommer dit, inte först när raden redigeras, och i begränsat läge visas syntaxfärgerna direkt.
- Markdown-förhandsvisningen visar hela dokumentet efter ”Gå till definition”, inte bara dess rubrik.

## Språkservrar
- Hovringstexter visar kod, rubriker, betoning och HTML-tecken som sådana, utan backticks, asterisker eller `&lt;`; ett klick på ordet under en öppen hovringsruta placerar markören, och en hovringsruta försvinner när en ångring ändrar dess text.
- Felmeddelandet visas när pekaren vilar på problemet, inte bara när du hoppar dit.
- Signaturhjälpen öppnas när en komplettering lämnar markören inuti ett anrop, följer markören när ett infällt tips före den ändrar bredd, visar sin dokumentation som formaterad text, hänger med när du skriver snabbare än servern svarar och fungerar i Java.
- Kompletteringslistor stängs när markören flyttas någon annanstans, och en fil med två servrar, som CSS med Emmet, listar den andra serverns poster när den första inte har några. Lua-kompletteringar infogar sina parenteser och platshållare, och Lua visar infällda tips.
- Snabbkorrigeringar utelämnar de refaktoreringar som servern stänger av; CSS-serverns korrigeringar tillämpas; namnbyte med gopls och clangd når filer som ingen redigerare har öppna, även andra gången.
- ”Öppna snabbt” hittar symboler med `#` medan en redigerares server körs, går till `file:line`, hittar filerna som Git spårar trots att en ignoreringsregel täcker dem och öppnar en vald symbol med namnet markerat; ”Bakåt” efter ”Gå till definition” in i en nyöppnad fil tar ett steg.
- Statusfältet erbjuder att installera den saknade huvudservern för HTML och CSS i stället för en andra.

## Kör, testa och felsök
- Testutdata från go test och nextest läses som text, och ”Utdata från testkörningen” öppnas i början; ett test som användaren stoppar räknas inte längre som misslyckat.
- ”Hitta tester” med nextest listar testerna; en mapp utan testverktyg, eller med ett verktyg som inte kan lista (Python utan pytest), förklarar varför i stället för att visa en tom panel; efter enbart listning visar panelen ”Inga tester har körts ännu”.
- ”Felsök test” bygger Rust-testprogrammet för testets eget paket och stoppar ett misslyckat Python-test en gång, inte igen när pytest avslutas.
- Felsökaren stannar vid en Rust-panic med aktuella verktygskedjor, visar utdata från Go-program, håller adaptermeddelanden åtskilda från programutdata och förblir responsiv med 200 000 rader utdata.
- Två variabler med samma namn visas på var sin rad; en saknad felsökningsadapter namnger språket; en ändrad `launch.json` syns i menyn direkt, och den valda konfigurationen visas i sin meny.
- Testsymbolen i marginalen klipps inte längre av, och ett klick på den kör testet i stället för att sätta en brytpunkt.

## Agenter
- Agentpanelen visar ”Inga sessioner ännu” med ett sätt att starta en, så länge en mapp inte har någon.
- Efter tillbakaspolning anges en enskild fil som ”1 fil återställd”, en konversation visas en gång under ”Fortsätt”, ett OpenCode-fel visas en gång, och en tillbakaspolad Codex- eller OpenCode-flik kommer tillbaka efter en omstart med sin egen agent.
- En återupptagen Claude-session behåller varje posts egen tid; en omdöpt Claude-session och en arkiverad men öppen AI-flik kommer tillbaka efter omstarter; en misslyckad Claude-start visar sitt fel en gång.
- AI-inmatningsfältet tar redigerarens aktuella markering efter ett flikbyte, och ett OpenCode-fel erbjuder inte längre inloggning på Claude.
- I en Claude-flik öppnar /mcp MCP-överlägget och ett ensamt /config öppnar inställningarna; långa namn i agenternas överlägg radbryts i stället för att kortas av.

## Software Factory
- Stationsremsan för en arbetsorder är lika bred som sina stationer, räknar ”Acceptans” som nådd när arbetsordern har accepterats, och dess ”för 9 min sedan” fortsätter räkna medan ingen arbetsorder körs.
- Formuläret ”Ny arbetsorder” får plats i fönstret utan att bredda det, visar i grått vad som fortfarande saknas tills du skriver något, och dess tomma fält ”Kontrollkommando” behåller det du skriver.
- Rangordningens knappar är bara aktiva där de gör något, och konfigureringens bekräftelseknapp ser bara primär ut när den gör något.

## Filer, flikar och fönster
- Panelen Filer visar ”Mappen hittades inte” när den öppna mappen byter namn eller raderas och listar den igen när den är tillbaka; en mapp utan läsbehörighet säger det; ett dubbelklick behåller en fil i en egen flik.
- Klick i flikfältet når fliken under pekaren efter en omstart med återställda arbetsytor eller en fil som öppnats i en arbetsyta i bakgrunden, och flikar behåller sina symboler; en flik i bakgrunden visar osparade ändringar.
- En ny flik från ”+” öppnas där fönstret står nu; ”Slå ihop alla fönster” slår ihop varje fönster med dess innehåll; ⌘W stänger inställningarna och ACP-registrets fönster.
- Arbetsytor som återställs vid start behåller sin flikordning och tar tillbaka bild-, PDF- och ritningsflikar; förtroendefrågan för en arbetsyta i bakgrunden väntar tills arbetsytan kommer fram.
- Ersätt i projektet når filer vars återställda flik inte har visats än, och kommandopaletten öppnas framför sidofältet och inspektören i den aktuella fliken.

## Terminal och Git
- Det hopfällda blockets ”⋯ dolda rader: 3” fälls ut med ett klick, och fältet för ett kommandoblock täcker inte längre kommandot.
- Efter ett nekat grenbyte visar Git-panelen den aktuella grenen; när du ångrar ett commit-meddelande som AI skrivit tas även dess anteckning bort.

## Inställningar
- Priser och budgetar visas med decimalkomma där din region skriver ett; det öppna inställningsfönstret visar direkt ändringar som gjorts på en annan Mac, i menyerna eller i sidofältet.
- ”Claudes sparade regler” visar kolumnen ”Gäller för” i sin helhet.

## Appen
- Om du öppnar Dango igen direkt efter att ha avslutat det startar det, i stället för att visa ett fönster som genast försvinner; när du avslutar rapporteras inte längre att en fjärrarbetsytas anslutning har upphört, och dialogen för osparade ändringar namnger en enskild fil och säger ”Spara”.
- När du har litat på en mapp säger statusfältet inte längre att förslag bara körs i betrodda mappar.
- Dialogen för fjärranslutning säger att Git, tester, containrar och felsökaren körs på servern när du tillåter det, och panelen Containrar håller en containers ålder aktuell.
- Engelska texter skriver ”…” utan mellanslag före, som macOS gör, och i språk som skrivs från höger till vänster pekar filträdets och sökningens pilar åt rätt håll.
- JSON läses med serde_json 1.0.157, som åtgärdar två publicerade sårbarheter vid tolkning av opålitlig indata.
