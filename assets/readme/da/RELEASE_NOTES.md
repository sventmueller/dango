## Editor
- Shift-Tab rykker de linjer, den berører, et niveau ud, bevarer en markering af hele linjer og er et enkelt fortrydelsestrin, ligesom Tab; tomme linjer i en markering bliver stående, så Shift-Tab fortryder Tab.
- Enter indrykker efter de ord, der åbner en blok, og de ord, der lukker en, går tilbage til dybden af dens start; i Python går linjen efter `return`, `pass`, `raise`, `break` eller `continue` et niveau tilbage.
- CSS, SCSS og Less farves fuldt ud: selektorer, egenskaber, værdier, enheder og at-regler som `@font-face`. Lua får sine farver fra sin sprogserver, hvor ingen lexer farver det.
- Formatering med en sprogserver eller projektets Prettier holder markøren og markeringen på de tegn, den ikke ændrer, og bevarer linjeskiftet i slutningen af arkivet; “Formater dokument” og “Omdøb” tilbydes kun, hvor en server eller Prettier kan udføre dem.
- Et arkiv åbner med markøren i starten; et Latin-1-arkiv fortæller, hvorfor det åbner skrivebeskyttet; bjælken for et arkiv, der er ændret eller slettet uden for Dango, holder sine knapper ved højre kant.
- Skrivning ved flere markører fortrydes som skrivning ved én, et dobbelt mellemrum i kode bliver ikke længere til et punktum, og ⌥⇧F formaterer dokumentet i stedet for at skrive “Ï”.
- Blame i slutningen af linjen vises, så snart markøren kommer dertil, ikke først når linjen redigeres, og i begrænset tilstand vises syntaksfarverne med det samme.
- Markdown-eksemplet viser hele dokumentet efter “Gå til definition”, ikke kun dets overskrift.

## Sprogservere
- Hover-tekster viser kode, overskrifter, fremhævninger og HTML-tegn som sådan, uden backticks, stjerner eller `&lt;`; et klik på ordet under en åben hover placerer markøren, og en hover forsvinder, når fortryd ændrer dens tekst.
- Fejlmeddelelsen vises, når musemarkøren hviler på problemet, ikke kun når du springer til det.
- Signaturhjælpen åbner, når en fuldførelse efterlader markøren inde i et kald, følger markøren, når et inlay-tip foran den skifter bredde, viser sin dokumentation som formateret tekst, holder trit, når du skriver hurtigere, end serveren svarer, og virker i Java.
- Fuldførelseslister lukker, når markøren flytter sig et andet sted hen, og et arkiv med to servere, såsom CSS med Emmet, viser den anden servers poster, når den første ingen har. Lua-fuldførelser indsætter deres parenteser og pladsholdere, og Lua viser inlay-tips.
- Hurtige rettelser udelader de refaktoreringer, serveren slår fra; CSS-serverens rettelser anvendes; omdøbning med gopls og clangd når arkiver, som ingen editor har åbne, også anden gang.
- “Åbn hurtigt” finder symboler med `#`, mens en editors server kører, går til `file:line`, finder de arkiver, Git sporer, selvom en ignoreringsregel dækker dem, og åbner et valgt symbol med navnet markeret; “Tilbage” efter “Gå til definition” ind i et nyåbnet arkiv tager ét trin.
- Statuslinjen tilbyder at installere den manglende hovedserver til HTML og CSS i stedet for en ekstra.

## Kørsel, test og fejlfinding
- Output fra go test og nextest læses som tekst, og “Output fra testkørslen” åbner ved starten; en test, som brugeren stopper, tæller ikke længere som mislykket.
- “Find tests” med nextest viser testene; en mappe uden testværktøj, eller med et værktøj, der ikke kan liste (Python uden pytest), siger hvorfor i stedet for at vise et tomt panel; efter blot at have listet siger panelet “Ingen test kørt endnu”.
- “Fejlfind test” bygger Rust-testprogrammet fra testens egen pakke og stopper en fejlende Python-test én gang, ikke igen ved pytests afslutning.
- Debuggeren stopper ved en Rust-panic med aktuelle toolchains, viser output fra Go-programmer, holder adapterens meddelelser adskilt fra programmets output og forbliver responsiv med 200.000 linjers output.
- To variabler med samme navn vises hver i sin egen række; en manglende debug-adapter nævner sproget; en ændret `launch.json` vises straks i menuen, og den valgte konfiguration vises i sin menu.
- Testikonet i margenen bliver ikke længere skåret af, og et klik på det kører testen i stedet for at sætte et brudpunkt.

## Agenter
- Agentpanelet siger “Ingen sessioner endnu” og tilbyder at starte en, så længe en mappe ikke har nogen.
- Efter tilbagespoling omtales et enkelt arkiv som “1 arkiv gendannet”, en samtale vises én gang under “Fortsæt”, en OpenCode-fejl vises én gang, og en tilbagespolet Codex- eller OpenCode-fane vender tilbage efter en genstart med sin egen agent.
- En genoptaget Claude-session bevarer hver posts eget tidspunkt; en omdøbt Claude-session og en arkiveret, men åben AI-fane vender tilbage efter genstarter; en mislykket Claude-start viser sin fejl én gang.
- AI-indtastningsfeltet overtager editorens aktuelle markering efter et faneskift, og en OpenCode-fejl tilbyder ikke længere at logge ind på Claude.
- I en Claude-fane åbner /mcp MCP-oversigten, og et /config alene åbner indstillingerne; lange navne i agenternes oversigter ombrydes i stedet for at blive afkortet.

## Software Factory
- Stationsbjælken for en arbejdsordre er lige så bred som dens stationer, regner “Accept” som nået, når der er accepteret, og dens “for 9 min siden” tæller videre, også når ingen arbejdsordre kører.
- Formularen “Ny arbejdsordre” passer ind i vinduet uden at gøre det bredere, viser med gråt, hvad der stadig mangler, indtil du skriver noget, og dens tomme felt “Kontrolkommando” beholder det, du skriver.
- Ranglistens knapper er kun aktive, hvor de gør noget, og opsætningens bekræft-knap ligner først en primær knap, når den gør noget.

## Arkiver, faner og vinduer
- Panelet Arkiver siger “Mappen blev ikke fundet”, når den åbne mappe omdøbes eller slettes, og viser den igen, så snart den er tilbage; en mappe uden læseadgang siger det; et dobbeltklik holder et arkiv i sin egen fane.
- Klik på fanelinjen rammer fanen under musemarkøren efter en genstart med gendannede arbejdsområder, eller når et arkiv åbnes i et arbejdsområde i baggrunden, og faner beholder deres symboler; en fane i baggrunden viser ikke-gemte ændringer.
- En ny fane fra “+” åbner, hvor vinduet står nu; “Kombiner alle vinduer” samler hvert vindue med dets indhold; ⌘W lukker indstillingerne og vinduet med ACP-registret.
- Arbejdsområder, der gendannes ved start, beholder rækkefølgen af deres faner og bringer billed-, PDF- og tegningsfaner tilbage; tillidsspørgsmålet for et arbejdsområde i baggrunden venter, til det kommer frem.
- Erstat i projektet når arkiver, hvis gendannede fane endnu ikke er blevet vist, og kommandopaletten åbner foran indholdsoversigten og inspektøren i den aktuelle fane.

## Terminal og Git
- En sammenfoldet bloks “⋯ skjulte linjer: 3” folder ud ved et klik, og bjælken på en kommandoblok dækker ikke længere kommandoen.
- Efter et afvist branch-skift viser Git-panelet den aktuelle branch; fortryder du en commit-meddelelse, som AI har skrevet, fjernes dens note også.

## Indstillinger
- Priser og budgetter vises med decimalkomma, hvor dine landeindstillinger bruger et; det åbne indstillingsvindue viser straks ændringer foretaget på en anden Mac, i menuerne eller i indholdsoversigten.
- “Claudes gemte regler” viser sin kolonne “Gælder for” helt.

## App
- Åbner du Dango igen lige efter at have afsluttet det, starter det i stedet for at vise et vindue, der straks forsvinder; afslutning melder ikke længere, at forbindelsen til et fjernarbejdsområde er afsluttet, og dialogen om ikke-gemte ændringer nævner et enkelt arkiv ved navn og siger “Gem”.
- Når du har stolet på en mappe, siger statuslinjen ikke længere, at forslag kun kører i betroede mapper.
- Dialogen til fjernforbindelser siger, at Git, tests, containere og debuggeren kører på serveren, så snart du tillader det, og panelet Containere holder en containers alder opdateret.
- Engelske tekster skriver “…” uden mellemrum foran, som macOS gør, og i sprog, der skrives fra højre mod venstre, peger pilene i arkivtræet og søgningen den rigtige vej.
- JSON læses med serde_json 1.0.157, som retter to offentliggjorte sårbarheder i parsning af upålideligt input.
