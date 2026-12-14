## Editor
- Prettier wijzigt je tekst alleen nog als het het hele bestand heeft gelezen en volledig heeft geantwoord; anders blijft de tekst zoals hij was en vertelt Dango je waarom. De opmaak wordt op de achtergrond berekend en als één herstelstap toegepast, en wat je intussen typt, wordt nooit overschreven.
- Het formatteren van een groot bestand en het herstellen van een hernoeming over meerdere bestanden nemen veel minder geheugen in beslag: een bestand van 6 MB formatteren vraagt op het hoogtepunt ongeveer een derde minder.
- Diagnoses, semantische kleuren en het overzicht houden het typen aan het begin van een groot bestand bij, zonder elke markering afzonderlijk te verschuiven.
- Vervang in project en wijzigingen van taalservers over meerdere bestanden zoeken hun bestanden buiten de hoofdthread op en controleren vóór het toepassen opnieuw of elk bestand ongewijzigd is en de map nog steeds vertrouwd, zodat je kunt blijven typen en niet-bewaarde wijzigingen behouden blijven.

## Agents en terminals
- Terwijl een agent streamt, een terminal uitvoer toont en diagnoses binnenkomen, gaan je invoer en klikken voor; de updates op de achtergrond wachten hooguit een paar frames en blijven doorlopen.
- Gesloten editors, AI-tabbladen en terminals geven hun geheugen meteen vrij, en de tijdlijnen van agents en de kopieermodus van de terminal houden geen tweede kopie meer bij van wat ze tonen.

## Docker, Git en Prettier
- Uitvoer die wordt afgekapt of groter is dan de limiet, geldt als fout in plaats van als gedeeltelijk succes, en een programma dat zijn uitvoer open houdt, wordt bij het verstrijken van de termijn gestopt.

## Instellingen
- Een gewijzigde instelling geldt zodra ze is bewaard; mislukt het bewaren, dan blijft overal de vorige waarde staan.

## Dango Server
- Berichten tussen Dango en de server en terminaluitvoer zijn niet alleen in aantal maar ook in grootte begrensd, zodat een trage verbinding het geheugen niet kan vullen, en het stoppen van een sessie komt altijd door.
- Voor elk soort verzoek is uitdrukkelijk vastgelegd of het via het netwerk mag binnenkomen.

## iPhone
- Toestemmingsverzoeken van Claude-sessies kun je op de iPhone beantwoorden met elke optie van de kaart, zoals een opdracht voor de hele sessie toestaan, ook voordat de agent zijn sessie een naam heeft gegeven.
