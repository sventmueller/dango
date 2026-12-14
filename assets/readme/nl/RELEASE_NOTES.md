## Editor
- Tekst die je typt terwijl een bestand wordt bewaard, kan na een crash niet meer verloren gaan: de herstelkopie wordt pas verwijderd als het document echt is bewaard, en een oudere kopieertaak kan een nieuwere kopie niet wissen en een verwijderde niet terugbrengen.
- Bewaren komt altijd tot een einde: als de schijf bezet of niet beschikbaar is, probeert Dango het een beperkte tijd opnieuw zonder vast te lopen, vertelt je daarna waarom en houdt je niet-bewaarde wijzigingen in de editor in plaats van te blijven hangen of succes te melden.
- Bestanden openen en bewaren gaat voor op voorvertoningen en onderhoud op de achtergrond, zodat een trage Markdown-voorvertoning of een drukke map ⌘S niet meer ophoudt; instellingen en vensterindelingen worden niet meer op de hoofdthread geschreven als de schijf bezet is.
- Ga naar definitie, Zoek gebruik en de symbolenlijst bereiden hun resultaten buiten de hoofdthread voor, zoeken elke regel rechtstreeks op in plaats van het bestand opnieuw te lezen en negeren antwoorden die binnenkomen nadat je hebt getypt of van tabblad bent gewisseld.
- Als je een voorstel van de voorspelling accepteert, wordt alleen het gewijzigde deel van het document vervangen, en de controle op geheimen voordat tekst naar een externe aanbieder gaat, geldt nu precies voor de tekst die wordt verstuurd, ook als een bestand opnieuw wordt geopend met andere inhoud.

## Agents
- Bestanden aan een bericht toevoegen leest ze niet meer op de hoofdthread; grote bestanden en regelfragmenten worden maar zo ver gelezen als nodig, en bijlagen houden hun volgorde, hoe lang elke bijlage ook duurt.
- API-sleutels worden uit de sleutelhanger gelezen op het moment dat ze nodig zijn in plaats van de hele sessie in het geheugen te blijven, daarna uit het geheugen gewist en buiten diagnostische uitvoer gehouden.
- Dango houdt bij hoeveel geheugen zijn terminals, editors, agentgeschiedenissen en afbeeldingen innemen en geeft bij geheugentekort gegevens vrij van tabbladen die een tijd niet in beeld zijn geweest, zonder geschiedenis, scrollback, selecties of niet-bewaarde tekst aan te raken.

## Beveiliging
- Het vertrouwen in een project volgt nu de map waarnaar een link verwijst: een link die naar een andere map wordt verplaatst, wordt opnieuw gecontroleerd, en een onleesbaar vertrouwensbestand blokkeert wijzigingen in plaats van te worden overschreven.

## Dango Server
- Verzoeken aan agents krijgen altijd een antwoord: een mislukte start, een crash tijdens een verzoek of een verbroken verbinding beëindigt de wachtende verzoeken met een duidelijke reden, een nieuw proces neemt het over en geen enkel commando wordt twee keer uitgevoerd; de wachtrij heeft een beperkte omvang en houdt altijd ruimte vrij om een sessie te stoppen.

## iPhone
- Een thread geldt als bezig zolang zijn agents op de achtergrond draaien, ook nadat zijn eigen antwoord is afgelopen.
- CI-runs en jobs die zijn overgeslagen, geannuleerd of zonder resultaat zijn geëindigd, verschijnen als zodanig in grijs in plaats van als geslaagd, en een overgeslagen job meldt dat hij geen log heeft in plaats van te beweren dat de repository niet bestaat.
- Concepten van de Software Factory kunnen op de iPhone worden getoond, bewerkt, gestart en verwijderd; een geopend concepttabblad neemt de wijzigingen van de iPhone over, en de iPhone maakt verbinding met een herstarte server in plaats van met de verouderde.
