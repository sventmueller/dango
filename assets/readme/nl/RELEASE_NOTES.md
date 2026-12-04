## Software Factory
- ‘Nieuwe werkorder…’ opent een concepttabblad in plaats van een klein venster. Je beschrijft het doel in hetzelfde invoerveld als in het AI-tabblad, met Markdown, en kunt bestanden, afbeeldingen en tekst erin slepen of plakken; de app bewaart kopieën ervan bij de werkorder en controleert tekstbijlagen op geheimen voordat hij begint.
- Kies zelf het verloop: bij ‘Met planning’ schrijft eerst een planner de specificatie, ‘Direct’ begint meteen met bouwen.
- Met planning kan de planner je vragen stellen, die je in het tabblad beantwoordt, of een groot doel opsplitsen in twee tot acht deelorders. Je kunt ze samenvoegen, laten vallen of van commentaar voorzien voordat ze worden aangemaakt; een deelorder die van een andere afhangt, wacht tot die is overgenomen en begint dan op de nieuwe stand.
- Het werkordertabblad toont wat er nu gebeurt: de beurt, de tijd, de kosten en de laatste toolaanroepen. Vragen van de builder tonen hun tekst met een antwoordveld, toestemmingsverzoeken tonen het commando met ‘Sta toe’ en ‘Weiger’.
- Je beoordeelt de diff in het tabblad zelf: accepteer of verwerp elke hunk, markeer bestanden als bekeken en zie de bevindingen van de reviewer naast hun hunk.
- Het testrapport heeft twee niveaus: eerst de criteria, de geslaagde controles en de kosten, al het andere onder ‘Details’.
- Een project zonder bevestigde controlecommando’s begint met een instelstap die ze herkent, je laat kiezen wat wordt meegekopieerd en een proefrun uitvoert in een eigen worktree; alleen een groene proefrun bevestigt de instellingen.
- Duidelijkere namen: ‘Testrapport’, ‘Controles’, ‘Toegestane paden’ en ‘Helper’. Het lege overzicht legt de vier stappen van een werkorder uit.

## AI-tabblad
- In Claude-tabbladen gaat een subagent of shellcommando dat langer dan 10 seconden duurt naar de achtergrond, zodat het gesprek doorgaat terwijl het werkt.
- De link naar het achtergrondwerk verschijnt alleen in Claude-tabbladen, de enige waar hij iets doet.
- Een Codex-commando dat de sandbox weigert, verschijnt nu als eigen commandokaart, ook als Codex het vanuit een script uitvoerde.
- Met een Claude-abonnement toont een gewist gesprek geen kosten in dollars meer.

## Werkruimtes
- Het welkomsttabblad van een werkruimte is de startpagina van het project: naam, pad, branch, gewijzigde bestanden en CI-status, ‘Aan de slag’ met een nieuwe AI-thread, terminal, Open snel en werkorder, en ‘Verdergaan’ met de nieuwste agentsessies van de map.
- Bij het starten verschijnt het venster na een halve seconde, ook met veel werkruimtes: de werkruimtes buiten beeld komen direct daarna terug.
- De selectie in de werkruimtelijst blijft grijs als de lijst de toetsenbordfocus heeft.

## Editor
- Inlay-hints van rust-analyzer verschijnen zodra het het project heeft geladen, zonder eerst te scrollen of te typen.
