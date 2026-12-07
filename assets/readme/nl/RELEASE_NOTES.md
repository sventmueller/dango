## Editor
- Shift-Tab verkleint de inspringing van de regels die het raakt met één niveau, behoudt een selectie van hele regels en is in één stap te herstellen, net als Tab; lege regels in een selectie blijven zoals ze zijn, zodat Shift-Tab het effect van Tab terugdraait.
- Enter springt in na de woorden die een blok openen, en de woorden die er een sluiten gaan terug naar de diepte van het begin ervan; in Python gaat de regel na `return`, `pass`, `raise`, `break` of `continue` één niveau terug.
- CSS, SCSS en Less krijgen volledig kleur: selectors, eigenschappen, waarden, eenheden en at-rules zoals `@font-face`. Lua krijgt zijn kleuren van zijn taalserver waar geen lexer het kleurt.
- Opmaken met een taalserver of de Prettier van het project houdt de cursor en selectie op de tekens die het niet wijzigt en behoudt het regeleinde aan het eind van het bestand; „Formatteer document” en „Wijzig naam” worden alleen aangeboden waar een server of Prettier ze kan uitvoeren.
- Een bestand opent met de cursor aan het begin; een Latin-1-bestand zegt waarom het als alleen-lezen opent; de balk voor een bestand dat buiten Dango is gewijzigd of verwijderd, houdt zijn knoppen aan de rechterrand.
- Typen bij meerdere cursors wordt hersteld zoals typen bij één cursor, een dubbele spatie in code wordt niet langer een punt, en ⌥⇧F formatteert het document in plaats van „Ï” te typen.
- Blame aan het regeleinde verschijnt zodra de cursor er staat, niet pas nadat de regel is bewerkt, en in de beperkte modus zijn de syntaxiskleuren er meteen.
- De Markdown-voorvertoning toont na „Ga naar definitie” het hele document, niet alleen de kop.

## Taalservers
- Hoverteksten tonen code, koppen, nadruk en HTML-tekens als zodanig, zonder backticks, sterretjes of `&lt;`; een klik op het woord onder een open hover plaatst de cursor, en een hover verdwijnt wanneer herstellen de tekst ervan wijzigt.
- De foutmelding verschijnt wanneer de aanwijzer op het probleem rust, niet pas wanneer je ernaartoe springt.
- Hulp bij signaturen opent nadat een aanvulling de cursor binnen een aanroep laat staan, volgt de cursor wanneer een inlay-hint ervoor van breedte verandert, toont de documentatie als opgemaakte tekst, houdt bij wanneer je sneller typt dan de server antwoordt, en werkt in Java.
- Aanvullingslijsten sluiten wanneer de cursor ergens anders heen gaat, en een bestand met twee servers, zoals CSS met Emmet, toont de items van de tweede server wanneer de eerste er geen heeft. Lua-aanvullingen voegen hun haakjes en placeholders in, en Lua toont inlay-hints.
- Snelle oplossingen laten de refactorings weg die de server uitschakelt; de oplossingen van de CSS-server worden toegepast; hernoemen met gopls en clangd bereikt bestanden die in geen enkele editor open zijn, ook de tweede keer.
- „Open snel” vindt symbolen met `#` terwijl de server van een editor draait, gaat naar `file:line`, vindt de bestanden die Git volgt hoewel een negeerregel ze dekt, en opent een gekozen symbool met de naam geselecteerd; „Terug” na „Ga naar definitie” naar een daarvoor geopend bestand kost één stap.
- De statusbalk biedt aan de ontbrekende hoofdserver van HTML en CSS te installeren in plaats van een tweede.

## Uitvoeren, testen en debuggen
- Testuitvoer van go test en nextest is als tekst te lezen, en „Uitvoer van de testrun” opent aan het begin; een test die de gebruiker stopt, telt niet langer als mislukt.
- „Zoek tests” met nextest toont de tests; een map zonder testtool, of een waarvan de tool geen lijst kan maken (Python zonder pytest), zegt waarom in plaats van een leeg paneel te tonen; na alleen het opsommen zegt het paneel „Nog geen tests uitgevoerd”.
- „Debug test” bouwt het Rust-testprogramma van het pakket waarin de test staat en stopt een mislukte Python-test één keer, niet nog eens bij het afsluiten van pytest.
- De debugger stopt bij een Rust-panic met actuele toolchains, toont de uitvoer van Go-programma's, houdt berichten van de adapter gescheiden van de programma-uitvoer en blijft reageren bij 200.000 regels uitvoer.
- Twee variabelen met dezelfde naam staan elk in een eigen rij; een ontbrekende debugadapter noemt de taal; een gewijzigde `launch.json` verschijnt meteen in het menu, en de gekozen configuratie is in het menu te zien.
- Het testsymbool in de marge wordt niet langer afgekapt, en een klik erop voert de test uit in plaats van een breakpoint te zetten.

## Agents
- Het agentpaneel zegt „Nog geen sessies” met een manier om er een te starten zolang een map er geen heeft.
- Na het terugspoelen heet een enkel bestand „1 bestand hersteld”, staat een gesprek één keer onder „Verdergaan”, verschijnt een OpenCode-fout één keer en komt een teruggespoeld Codex- of OpenCode-tabblad na een herstart terug met zijn eigen agent.
- Een hervatte Claude-sessie behoudt de eigen tijd van elk item; een hernoemde Claude-sessie en een gearchiveerd maar open AI-tabblad komen na herstarts terug; een mislukte start van Claude toont de fout één keer.
- Het AI-invoerveld neemt na het wisselen van tabblad de huidige selectie van de editor over, en een OpenCode-fout biedt niet langer aan om bij Claude in te loggen.
- In een Claude-tabblad opent /mcp de MCP-overlay en opent een losse /config de instellingen; lange namen in de overlays van de agents lopen door op de volgende regel in plaats van te worden afgekapt.

## Software Factory
- De stationsbalk van een werkorder is zo breed als zijn stations, telt „Acceptatie” als bereikt zodra er is geaccepteerd, en zijn „9 min geleden” blijft doortellen terwijl er geen werkorder loopt.
- Het formulier „Nieuwe werkorder” past in het venster zonder het te verbreden, toont in grijs wat nog ontbreekt tot je iets invult, en het lege veld „Controlecommando” behoudt wat je typt.
- De knoppen van de ranglijst zijn alleen actief waar ze iets doen, en de bevestigingsknop van het instellen ziet er pas als hoofdactie uit zodra hij iets doet.

## Bestanden, tabbladen en vensters
- Het paneel Bestanden zegt „Map niet gevonden” wanneer de geopende map wordt hernoemd of verwijderd en toont hem weer zodra hij terug is; een map zonder leestoegang zegt dat; een dubbelklik houdt een bestand in een eigen tabblad.
- Klikken op de tabbalk bereiken het tabblad onder de aanwijzer na een herstart met herstelde werkruimten of nadat een bestand in een werkruimte op de achtergrond is geopend, en tabbladen behouden hun symbolen; een tabblad op de achtergrond toont niet-bewaarde wijzigingen.
- Een nieuw tabblad via „+” opent waar het venster nu staat; „Voeg alle vensters samen” voegt elk venster met zijn inhoud samen; ⌘W sluit de instellingen en het venster van het ACP-register.
- Werkruimten die bij het starten worden hersteld, behouden de volgorde van hun tabbladen en brengen afbeeldings-, PDF- en tekeningtabbladen terug; de vertrouwensvraag van een werkruimte op de achtergrond wacht tot die naar voren komt.
- Vervangen in het project bereikt bestanden waarvan het herstelde tabblad nog niet is getoond, en het opdrachtpalet opent in het huidige tabblad vóór de navigatiekolom en de inspecteur.

## Terminal en Git
- „⋯ verborgen regels: 3” van een ingeklapt blok klapt met een klik uit, en de balk van een commandoblok bedekt het commando niet langer.
- Na een geweigerde branchwissel toont het Git-paneel de huidige branch; het herstellen van een door AI geschreven commitbericht verwijdert ook de bijbehorende notitie.

## Instellingen
- Prijzen en budgetten verschijnen met de decimale komma waar je regio er een gebruikt; het open instellingenvenster toont wijzigingen op een andere Mac, in de menu's of in de navigatiekolom meteen.
- „Bewaarde regels van Claude” toont de kolom „Geldt voor” volledig.

## App
- Dango direct na het stoppen opnieuw openen start het, in plaats van een venster te tonen dat meteen verdwijnt; stoppen meldt niet langer het einde van de verbinding van een externe werkruimte, en het dialoogvenster voor niet-bewaarde wijzigingen noemt een enkel bestand bij naam en zegt „Bewaar”.
- Nadat je een map hebt vertrouwd, zegt de statusbalk niet langer dat voorstellen alleen in vertrouwde mappen werken.
- Het dialoogvenster voor externe verbindingen zegt dat Git, tests, containers en de debugger op de server draaien zodra je dat toestaat, en het paneel Containers houdt de leeftijd van een container actueel.
- Engelse teksten schrijven „…” zonder spatie ervoor, zoals macOS, en in talen die van rechts naar links lopen wijzen de pijlen van de bestandsstructuur en het zoeken de goede kant op.
- JSON wordt gelezen met serde_json 1.0.157, dat twee gepubliceerde kwetsbaarheden bij het verwerken van niet-vertrouwde invoer verhelpt.
