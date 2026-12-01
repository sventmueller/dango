## Terminal
- Att ändra storlek på ett fönster medan en terminal är bakåtrullad i sin historik får inte längre Dango att krascha.
- Ett program som skickar mer än 64 KB till urklipp lämnar inte längre en avkortad del där; Dango ignorerar hela begäran.
- Ett sällsynt fall där en terminal kort visade en äldre skärm efter rullning eller storleksändring är åtgärdat.

## AI-flik
- Inloggning på Codex, eller på en MCP-server via Codex, talar nu om huruvida den lyckades, och en öppen dialogruta visar det nya läget.

## Git
- Dango läser ett repos `.git`-fil exakt som Git gör, högst 1 MiB av den och aldrig via en länk, så att ett preparerat repo inte längre kan få Dango att läsa gigabyte eller en fil som länken pekar på.
