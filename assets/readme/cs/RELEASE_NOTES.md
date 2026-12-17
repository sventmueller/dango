## Server
- Server teď uchovává panely agentů a terminálů pracovních prostorů, které provozuje. Panel otevřený na Macu nebo iPhonu je všude týž panel, i u pracovních prostorů na vzdálených serverech, a panel ve složce, které ještě nedůvěřujete, se zobrazuje zamčený, dokud jí nebudete důvěřovat.
- Mac a iPhone zůstávají se serverem při změnách sítě, restartech i opětovných připojeních: prompt odejde jen jednou, žádná aktualizace se neztratí, a kde zůstává nejasné, zda zpráva dorazila, aplikace to řekne, místo aby ji poslala znovu.

## iPhone
- iPhone čte panely ze serveru, takže vlákno otevřené na Macu se objeví hned.

## Pod kapotou
- Aplikace volá systém na více místech přes ověřená rozhraní a CloudKit a Zpřístupnění přes zkontrolované vazby.

## Agenti
- Ověřeno s Claude Code 2.1.352, Codex 0.179.0 a OpenCode 2.6.3.
