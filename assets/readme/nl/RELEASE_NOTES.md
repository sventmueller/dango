## Linux-server
- Een Linux-server biedt de iPhone nu alles wat een Mac biedt, ook terwijl je Mac uit staat: Git-status, diffs, commit en push, bestanden bladeren, bekijken, aanmaken en bewaren, CI-runs met hun logs, herstarten en repareren, elke agent die op de host is geïnstalleerd in plaats van drie vaste, en de Software Factory.
- De iPhone laat je weten wanneer een agent op een Linux-server klaar is, een werkorder op je wacht of een pipeline is mislukt, en vraagt je daar om de toestemmingen van een agent.
- Git, CI en de Software Factory op een Linux-server gebruiken de eigen inloggegevens van de host (gh, glab of omgevingsvariabelen); er wordt niets van je Mac overgenomen.
- De Software Factory op een Linux-server voert zijn controles en de opdrachten van agents uit in een bubblewrap-sandbox. Zonder werkende bubblewrap blijft hij uit, en de iPhone zegt waarom.
- Vanaf Linux 6.12 blokkeert de sandbox ook verbindingen met abstracte sockets en signalen naar processen daarbuiten, en houdt hij bestanden met inloggegevens verborgen die pas na de start ontstaan.

## iPhone
- Werkruimtes van een Linux-server verschijnen niet meer dubbel terwijl je Mac ze open heeft.
