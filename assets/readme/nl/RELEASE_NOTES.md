## Externe werkruimtes
- ‘Externe computer…’ onder ‘+’ in het paneel Werkruimtes opent een werkruimte op een andere machine via SSH, naast je mappen. Terminals en AI-agents draaien daar; de rij toont het account, de map en de verbinding, en het contextuele menu biedt ‘Maak opnieuw verbinding’, ‘Maak los’ en ‘Wijzig verbinding…’. Na een herstart maakt ze weer verbinding.
- De bestandenlijst, zoeken, ‘Open snel’ en de voorvertoning werken op een alleen-lezen kopie van de bestanden die de server volgt. Bewaren, aanmaken, hernoemen en verwijderen gebeuren op de server.
- Git draait op de server: status, stagen, commit, weggooien, stash en push, met de wijzigingsmarkeringen in de editor.
- Taalservers draaien op deze Mac op de kopie, zonder iets te starten wat het project configureert. Tests, Prettier, Docker, doorgestuurde poorten, CI en herstelpunten draaien op de server zodra je ‘Voer uit op server’ hebt gekozen.
- De debugger start zijn adapter op de server voor Go, Node.js, Python en Rust (Rust heeft daar LLDB nodig); breakpoints worden in de bestanden van de kopie gezet en geraakt.

## Werkruimtes
- De stip van een werkruimte in het paneel Werkruimtes volgt meteen de agents ervan.
