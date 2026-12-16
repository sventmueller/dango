## Werkruimtes op servers
- Elke werkruimte staat nu op precies één server, die van je eigen Mac of een Linux-host, en elke client toont de lijst van die server: verbind de Mac-app of de iPhone-app met een server en de werkruimtes ervan zijn er, zonder ze opnieuw toe te voegen.
- Zowel de Mac-app als de iPhone-app maakt werkruimtes op een server aan en verwijdert ze. Het verwijderen van een werkruimte verwijdert nooit de map ervan; als er nog terminals of agents in draaien, noemt Dango ze en vraagt het voordat het ze stopt.
- Een server toevoegen en een werkruimte aanmaken zijn nu aparte stappen, zodat een server leeg kan beginnen. Op de iPhone kiest een nieuwe werkruimte een map in de thuismap van de server, kan ze een nieuwe aanmaken en vraagt ze om Face ID of je code voordat ze die map vertrouwt.
- Op Linux doet `ide-server workspace list|add|remove|rename|trust` hetzelfde vanaf de opdrachtregel.
- Bestaande werkruimtes, vertrouwde mappen en vensterindelingen worden bij de eerste start overgenomen.
- In de navigatiekolom toont een externe werkruimte zijn adres als `ssh://account:folder` in plaats van de verbindingsschakelaar, oranje zolang de verbinding verbroken is en rood als de verbinding mislukte; Opnieuw verbinden, Verbinding verbreken en Verbinding wijzigen staan in het contextmenu.

## iPhone
- PDF's, afbeeldingen, Office-documenten en andere bestanden waarvan de iPhone een voorvertoning toont, openen weer voor werkruimtes op een server die de iPhone rechtstreeks bereikt; voorheen kwamen ze alleen via iCloud, dat een Linux-server niet gebruikt.

## Agents
- Na elke beurt van Dango's ingebouwde agent toont het AI-tabblad 'N bestanden gewijzigd · Review': behoud of verwerp elke wijziging, maak een verwerping ongedaan en bewerk een deel ter plekke met een dubbelklik.
- Dango's agent kan niet meer in `.git` schrijven of opgeslagen inloggegevens lezen, zelfs niet als elke toestemming is gegeven, en weigert commando's die je thuismap, het project of de schijf zouden verwijderen.
- Een shellcommando van Dango's agent kan voor dat ene commando om netwerktoegang of extra beschrijfbare mappen vragen; je staat het één keer toe, voor de thread, of helemaal niet.
- Dango's agent bewerkt betrouwbaarder: meerdere vervangingen in één stap, tolerante vergelijking van inspringing en een duidelijke foutmelding als het bestand is gewijzigd sinds hij het las. Hij vindt ook definities en verwijzingen, hernoemt symbolen en past codeacties toe via de taalservers.
- Gecontroleerd met Claude Code 2.1.348 en Codex 0.178.0.

## Editor
- De goot toont gestagede en niet-gestagede wijzigingen in twee tinten, en de popover ervan staget, unstaget of herstelt een wijziging.
- Een nieuw paneel Problemen verzamelt de diagnoses van de taalservers en de fouten die in terminaluitvoer zijn gevonden, per bestand, filterbaar op ernst en bron.
- Voorkomens van het symbool onder de cursor worden gemarkeerd, lees- en schrijfacties in twee tinten, en boven definities verschijnen code lenses.
- Een bestand hernoemen in de bestandsboom werkt de imports bij die ernaar verwijzen, waar de taalserver dat ondersteunt.
- Kopieer een link naar de huidige regel of naar een commit voor GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps en sourcehut.
- De Vim-modus kent functies, klassen, opmerkingen en inspringing als tekstobjecten.
- Eigen taken met variabelen uit `tasks.json` in het project of voor alle projecten, met 'Voer taak uit' en 'Voer laatste taak opnieuw uit'; `.vscode/tasks.json` kan worden geïmporteerd.
- De debugger wijzigt variabelen terwijl hij is onderbroken en vult invoer aan in zijn console, waar de adapter dat ondersteunt.

## Git
- Push, pull en fetch vragen in een paneel om een wachtwoord of wachtwoordzin wanneer Git er een nodig heeft, en kunnen een HTTPS-wachtwoord in de sleutelhanger bewaren.
- Als er minder dan 500 bestanden zijn gewijzigd, leest Git alleen de status van die bestanden, waardoor grote repository's vlot blijven reageren.

## Projecten
- In vertrouwde mappen laadt Dango de omgeving van `direnv` (`.envrc`) en `mise` (`mise.toml`) voor terminals, taken en taalservers.
- Als er geen geschikte Node is geïnstalleerd, biedt Dango aan een geverifieerde LTS-versie te downloaden voor de JavaScript- en TypeScript-taalservers en de debugger.

## Betrouwbaarheid
- Dango merkt op wanneer het vastloopt of onverwacht is gestopt, legt dat vast in zijn log en biedt bij de volgende start een rapport aan; alles blijft op je Mac.
- Stoppen wacht niet meer achter een foutmelding over een werkruimte die verschijnt terwijl Dango stopt.
- Een hernoeming over meerdere bestanden direct daarna ongedaan maken, zet ook de bestanden terug die niet open zijn.
- De terminal stopt niet meer met tekenen wanneer meerdere vensters tegelijk om hun lettertype vragen.
- Hernoemde commando's in je eigen toetscombinaties worden automatisch overgenomen.
- Nadat een dubbelklik in de bestandsboom een bestand heeft geopend, gaat de volgende klik niet meer verloren: tabbladen van pdf’s, Word-documenten en archieven sluiten weer bij de eerste klik op hun sluitknop.
