## Požadavky
- Dotaz nebo plán, který agent jen zobrazil a nikdy nepoložil, už není kartou, na kterou nejde odpovědět ani ji zavřít; po skončení kola se stáhne a požadavek, na který jsi už odpověděl, se už nevrací jako čekající. Platí to pro Claude Code, Codex, OpenCode a agenty ACP, na Macu i na iPhonu.
- Tlačítko zavření u dotazu, povolení nebo plánu zamítne jen daný požadavek a nikdy nezastaví kolo agenta; kde agent nemůže zamítnout, aniž by se zastavil, je tlačítko skryté. Agenti ACP a OpenCode už neukončí svůj krok, když zamítneš.
- „Vždy zamítnout“ je samostatná volba a nikdy se nevybere pro jednorázové zamítnutí.
- Codex: formuláře MCP s povinnými poli jde vyplnit jako dotazy, dotazy se stejným textem se už navzájem nepřepisují a rané požadavky subagentů už nečekají donekonečna. OpenCode: požadavky subagentů se zobrazují a zodpovídají v relaci subagenta, i po obnovení, a odpověď, kterou se nepodaří odeslat, nechá požadavek otevřený k zodpovězení.

## iPhone
- Každá odpověď je vázaná přesně na svůj požadavek, takže staré oznámení už nemůže odpovědět na novější požadavek; Mac potvrdí, zda odpověď dorazila k agentovi, a pokud ne, dostaneš kartu i svůj koncept zpět spolu s důvodem. Hlasové odpovědi na toto potvrzení čekají také.
- Oznámení požadavků, na které jsi odpověděl jinde, zmizí, a napsaná zpráva odpoví na požadavek, jen když čeká právě jeden.
- „Agent je hotový“ přijde, až když agent, jeho subagenti a jeho práce na pozadí utichnou, ne pokaždé, když některý subagent skončí.

## Zestručnění
- Zatímco agent zestručňuje svůj kontext, počítá se na Macu i na iPhonu jako pracující, zprávy, které odešleš, čekají, dokud neskončí, a vlákno zobrazuje „Zestručňování kontextu…“.

## Mac
- Oznámení „… dokončil práci“ čeká po subagentech nebo práci na pozadí 20 sekund, takže už nepřichází, zatímco Claude přebírá jejich výsledky.
