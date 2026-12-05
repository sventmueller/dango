## Redigering
- Kommandopaletten (⇧⌘P) viser alle kommandoene i menylinjen med snarvei og menysti, og kjører dem slik menyen gjør.
- «Utvid markering» (⌃⇧⌘→) og «Forminsk markering» (⌃⇧⌘←) utvider markeringen trinn for trinn til koden rundt den og forminsker den igjen. Bretting, disposisjonen, navigasjonsstien og festet rulling virker nå også uten språktjener for Rust, Go, TypeScript, JavaScript, Python og JSON.
- Med flere markører havner en aksent som skrives med en død tast eller velges i menyen til en tast som holdes nede, ved hver markør, og en markør som legges til over eller under, havner der piltasten ville ført den, også ved siden av emoji og på linjer med linjebryting.
- Filer på 20 MB og mer, og filer med en linje på over 10 000 tegn, som minifiserte bundles, åpnes skrivebeskyttet uten farger, bretting og språktjener, med en melding over teksten.
- Det går raskere å skrive i svært store filer: I en fil på 10 MB vises hvert tastetrykk innen omtrent 11 ms.
- TypeScript og JavaScript viser innebygde tips for parameternavn og typer.
- Go-byggetagger som er satt som `goBuildTags` i prosjektets `.dango/settings.json`, når fram til gopls, slik at filer med byggebetingelser får sine feil og fullføringer.

## Endringer utenfra
- En git checkout eller en agent som endrer mange filer samtidig, holder ikke lenger appen opp.
- Åpne filer i mapper som fillisten aldri har utvidet, følger en endring på disken med én gang, ikke først når Dango kommer i forgrunnen.
- En redigering uten ulagrede endringer beholder markøren, linjen øverst på skjermen og angrehistorikken når en agent skriver om filen.
- En navneendring på tvers av flere filer angres i alle med ett ⌘Z, også i filer som ingen redigering viser, så lenge ingen av dem er endret siden.

## Verktøylinje
- Branch-knappen har fast bredde, så bytte av branch får ikke lenger verktøylinjen til å hakke; lange branch-navn kortes ned.
