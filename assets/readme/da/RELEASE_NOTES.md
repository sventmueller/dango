## Editor
- Kommandopaletten (⇧⌘P) viser alle kommandoer fra menulinjen med deres tastaturgenvej og menusti og udfører dem, som menuen gør.
- “Udvid det valgte” (⌃⇧⌘→) og “Formindsk det valgte” (⌃⇧⌘←) udvider markeringen trin for trin til koden omkring den og formindsker den igen. Foldning, dispositionen, brødkrummerne og fastgjort rulning virker nu også uden sprogserver for Rust, Go, TypeScript, JavaScript, Python og JSON.
- Med flere markører indsættes en accent, der er skrevet med en død tast eller valgt i menuen for en tast, der holdes nede, ved hver markør, og en markør, der tilføjes ovenfor eller nedenfor, lander der, hvor piletasten ville føre hen, også ved siden af emoji og på ombrudte linjer.
- Filer på 20 MB og derover og filer med en linje på over 10.000 tegn, såsom minificerede bundles, åbnes skrivebeskyttet uden farver, foldning og sprogserver, med en besked over teksten.
- Det går hurtigere at skrive i meget store filer: I en fil på 10 MB vises hvert tastetryk inden for cirka 11 ms.
- TypeScript og JavaScript viser inlay-tips for parameternavne og typer.
- Go-build-tags, der er angivet som `goBuildTags` i projektets `.dango/settings.json`, når frem til gopls, så filer med build-betingelser får deres fejl og fuldførelser.

## Ændringer udefra
- Et git checkout eller en agent, der ændrer mange filer på én gang, holder ikke længere appen op.
- Åbne filer i mapper, som fillisten aldrig har foldet ud, følger straks en ændring på disken, ikke først når Dango kommer i forgrunden.
- En editor uden ikke-arkiverede ændringer beholder sin markør, linjen øverst på skærmen og sin fortryd-historik, når en agent omskriver dens fil.
- En omdøbning på tværs af flere filer fortrydes i dem alle med ét ⌘Z, også i filer, som ingen editor viser, så længe ingen af dem er ændret siden.

## Værktøjslinje
- Branch-knappen har en fast bredde, så det ikke længere får værktøjslinjen til at hakke, når du skifter branch; lange branch-navne forkortes.
