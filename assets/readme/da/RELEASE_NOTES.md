## Editor
- Tekst, du skriver, mens et arkiv gemmes, kan ikke længere gå tabt efter et nedbrud: gendannelseskopien fjernes først, når dokumentet virkelig er gemt, og et ældre kopijob kan hverken slette en nyere kopi eller bringe en fjernet tilbage.
- Gem når altid til ende: når disken er optaget eller utilgængelig, prøver Dango igen i et begrænset tidsrum uden at fryse, fortæller dig derefter hvorfor og beholder dine ikke-gemte ændringer i editoren i stedet for at hænge eller melde, at det lykkedes.
- Åbning og arkivering af arkiver går forud for eksempelvisninger og vedligeholdelse i baggrunden, så en langsom Markdown-eksempelvisning eller en travl mappe ikke længere holder ⌘S tilbage; indstillinger og vindueslayout skrives ikke længere på hovedtråden, når disken er optaget.
- Gå til definition, Find anvendelser og symbollisten forbereder deres resultater uden for hovedtråden, slår hver linje op direkte i stedet for at læse arkivet igen og ignorerer svar, der kommer, efter du har skrevet eller skiftet fane.
- Når du accepterer et forslag fra forudsigelsen, erstattes kun den ændrede del af dokumentet, og kontrollen af secrets, før tekst sendes til en ekstern udbyder, gælder nu præcis den tekst, der sendes, også når et arkiv åbnes igen med andet indhold.

## Agenter
- Når du vedhæfter arkiver til en besked, læses de ikke længere på hovedtråden; store arkiver og linjeuddrag læses kun så langt som nødvendigt, og bilag beholder deres rækkefølge, uanset hvor lang tid hvert enkelt tager.
- API-nøgler læses fra nøgleringen, når de bruges, i stedet for at blive i hukommelsen hele sessionen, slettes bagefter fra hukommelsen og holdes ude af diagnoseoutput.
- Dango holder øje med, hvor meget hukommelse dets terminaler, editorer, agenttidslinjer og billeder bruger, og frigiver ved hukommelsesmangel data fra faner, der ikke har været synlige et stykke tid, uden at røre historik, scrollback, markeringer eller ikke-gemt tekst.

## Sikkerhed
- Tillid til et projekt følger nu den mappe, et link peger på: et link, der flyttes til en anden mappe, kontrolleres igen, og et ulæseligt tillidsarkiv blokerer ændringer i stedet for at blive overskrevet.

## Dango Server
- Anmodninger til agenter får altid et svar: en mislykket start, et nedbrud under en anmodning eller en mistet forbindelse afslutter de ventende anmodninger med en klar årsag, en ny proces tager over, og ingen kommando køres to gange; køen er begrænset i størrelse og har altid plads til at stoppe en session.

## iPhone
- En tråd tæller som i gang, mens dens agenter kører i baggrunden, også efter at dens eget svar er slut.
- CI-kørsler og jobs, der blev sprunget over, annulleret eller sluttede uden resultat, vises som sådan i gråt i stedet for som gennemført, og et oversprunget job siger, at det ikke har nogen log, i stedet for at påstå, at repositoryet ikke findes.
- Kladder fra Software Factory kan vises, redigeres, startes og kasseres på iPhonen; en åben kladdefane tager iPhonens ændringer til sig, og iPhonen forbinder til en genstartet server i stedet for den forældede.
