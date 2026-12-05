## Redigerare
- Kommandopaletten (⇧⌘P) visar alla kommandon i menyraden med deras kortkommando och menysökväg och kör dem precis som menyn gör.
- ”Utöka markering” (⌃⇧⌘→) och ”Minska markering” (⌃⇧⌘←) utökar markeringen steg för steg till koden runt omkring och minskar den igen. Vikning, dispositionen, sökvägslisten och fäst rullning fungerar nu även utan språkserver för Rust, Go, TypeScript, JavaScript, Python och JSON.
- Med flera markörer hamnar en accent som skrivs med en död tangent eller väljs i menyn för en nedhållen tangent vid varje markör, och en markör som läggs till ovanför eller nedanför hamnar där piltangenten skulle ta den, även bredvid emoji och på radbrutna rader.
- Filer på 20 MB och mer, och filer med en rad längre än 10 000 tecken som minifierade bundles, öppnas skrivskyddade utan färger, vikning och språkserver, med ett meddelande ovanför texten.
- Att skriva i mycket stora filer går snabbare: i en fil på 10 MB visas varje tangent inom ungefär 11 ms.
- TypeScript och JavaScript visar infällda tips för parameternamn och typer.
- Go-byggtaggar som anges som `goBuildTags` i projektets `.dango/settings.json` når fram till gopls, så att filer med byggvillkor får sina fel och kompletteringar.

## Ändringar utifrån
- En git checkout eller en agent som ändrar många filer på en gång håller inte längre upp appen.
- Öppna filer i mappar som fillistan aldrig har fällt ut följer en ändring på disken direkt, inte först när Dango kommer fram.
- En redigerare utan osparade ändringar behåller sin markör, raden högst upp på skärmen och sin ångrahistorik när en agent skriver om dess fil.
- Ett namnbyte över flera filer ångras i alla med ett enda ⌘Z, även i filer som ingen redigerare visar, så länge ingen av dem har ändrats sedan dess.

## Verktygsfält
- Grenknappen har en fast bredd, så att byte av gren inte längre får verktygsfältet att hacka; långa grennamn kortas av.
