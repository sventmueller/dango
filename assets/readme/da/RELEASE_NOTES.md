## Terminal
- Når et vindue ændrer størrelse, mens en terminal er rullet tilbage i sin historik, går Dango ikke længere ned.
- Et program, der sender mere end 64 KB til udklipsholderen, efterlader ikke længere en afkortet del der; Dango ignorerer hele anmodningen.
- Et sjældent tilfælde, hvor en terminal kortvarigt viste en ældre skærm efter rulning eller ændring af størrelse, er rettet.

## AI-fane
- Når du logger ind på Codex, eller på en MCP-server via Codex, får du nu besked om, hvorvidt det lykkedes, og en åben dialog viser den nye tilstand.

## Git
- Dango læser et repositorys `.git`-fil præcis som Git, højst 1 MiB af den og aldrig gennem et link, så et forberedt repository ikke længere kan få Dango til at læse gigabytes eller en fil, som linket peger på.
