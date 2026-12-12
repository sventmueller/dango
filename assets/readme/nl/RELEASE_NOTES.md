## Dango Server
- Terminals, agentsessies, de Software Factory en de koppeling met de iPhone draaien nu in Dango Server, een achtergrondapp met een eigen symbool in de menubalk. Dango sluiten beëindigt ze niet meer: open Dango opnieuw en dezelfde terminals en threads gaan verder. Je stopt de server via zijn symbool in de menubalk, en hij vraagt het eerst zolang er agents, terminals met agents of werkorders actief zijn.
- De nieuwe instellingenpagina 'Server' toont sinds wanneer de server draait, zijn versie en de verbonden Macs en iPhones, en biedt starten bij inloggen, herstarten, stoppen en het log.
- Andere apparaten maken rechtstreeks verbinding via het netwerk, bijvoorbeeld via Tailscale of een ssh-tunnel, nadat je ze één keer hebt gekoppeld met een zescijferige code; elke verbinding is versleuteld, en elk gekoppeld apparaat kan worden verwijderd.
- Programma's in de terminal draaien nu onder 'Dango Server', dus vraagt macOS opnieuw om toestemmingen die je aan Dango had gegeven.

## Externe werkruimtes
- Op een host met de server van Dango geïnstalleerd draaien terminals en agents op de host zelf: ze gaan door als de verbinding wegvalt en zijn er weer als je opnieuw verbinding maakt. Dango maakt rechtstreeks verbinding via het netwerk als dat kan, en anders via ssh.
- Een Linux-server verschijnt via iCloud op de iPhone, ook terwijl je Mac uit staat; de Mac koppelt hem vanzelf de volgende keer dat hij verbinding maakt.
- Op een Linux-host zonder de server biedt Dango aan hem met één klik te installeren: Dango brengt de server voor x86_64 en arm64 mee, start hem met systemd bij het inloggen en houdt hem op de versie van Dango. 'Dango-server…' in het menu van de werkruimte installeert of verwijdert hem.

## iPhone
- Agents en terminals blijven zichtbaar en beantwoordbaar terwijl Dango op de Mac gesloten is, en 'Nieuwe AI-thread' start de sessie op de server.
- Directe servers stel je nu in bij de instellingen van de app in plaats van met een aparte knop in de lijst.

## Mac
- Het instellingenvenster groeit en krimpt mee met de tekstgrootte van de interface, en de rij heet nu 'Interface'.
- Updates downloaden alleen wat er sinds een van de laatste drie versies is veranderd, en de schijfkopie is kleiner.
- Wisselen van werkruimte in de schermvullende weergave laat het venster niet meer bevroren achter een stilstaand beeld.
- Het accountsonderdeel in de knoppenbalk toont een persoon in plaats van de vijfurenmeter.
- De logmap bewaart elk diagnoserapport in app.log.
