## Server
- Servern behåller nu agent- och terminalflikarna för de arbetsytor den kör. En flik som öppnas på Macen eller iPhone är samma flik överallt, även för arbetsytor på fjärrservrar, och en flik i en mapp som du ännu inte litar på visas låst tills du litar på den.
- Macen och iPhone håller kontakten med servern genom nätverksbyten, omstarter och återanslutningar: en prompt skickas bara en gång, ingen uppdatering går förlorad, och där det förblir oklart om ett meddelande kom fram säger appen det i stället för att skicka det igen.

## iPhone
- iPhone läser flikarna från servern, så en tråd som öppnas på Macen visas direkt.

## Under huven
- Appen anropar systemet genom kontrollerade gränssnitt på fler ställen, och CloudKit och Hjälpmedel genom granskade bindningar.

## Agenter
- Kontrollerad mot Claude Code 2.1.352, Codex 0.179.0 och OpenCode 2.6.3.
