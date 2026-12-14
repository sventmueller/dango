## Editor
- Tekst du skriver mens en fil lagres, kan ikke lenger gå tapt etter en krasj: gjenopprettingskopien fjernes først når dokumentet virkelig er lagret, og en eldre kopijobb kan verken slette en nyere kopi eller hente tilbake en fjernet.
- Lagring blir alltid ferdig: når disken er opptatt eller utilgjengelig, prøver Dango igjen en begrenset tid uten å fryse, forteller deg deretter hvorfor og beholder de ulagrede endringene i editoren i stedet for å henge eller melde at det gikk bra.
- Åpning og lagring av filer går foran forhåndsvisninger og vedlikehold i bakgrunnen, så en treg Markdown-forhåndsvisning eller en travel mappe holder ikke lenger igjen ⌘S; innstillinger og vindusoppsett skrives ikke lenger på hovedtråden når disken er opptatt.
- Gå til definisjon, Finn bruk og symbollisten forbereder resultatene utenfor hovedtråden, slår opp hver linje direkte i stedet for å lese filen på nytt og ser bort fra svar som kommer etter at du har skrevet eller byttet fane.
- Når du godtar et forslag fra forutsigelsen, erstattes bare den endrede delen av dokumentet, og kontrollen av hemmeligheter før tekst sendes til en ekstern leverandør, gjelder nå nøyaktig teksten som sendes, også når en fil åpnes på nytt med annet innhold.

## Agenter
- Å legge ved filer i en melding leser dem ikke lenger på hovedtråden; store filer og linjeutdrag leses bare så langt som nødvendig, og vedleggene beholder rekkefølgen uansett hvor lang tid hvert av dem tar.
- API-nøkler leses fra nøkkelringen når de brukes, i stedet for å ligge i minnet hele økten, slettes fra minnet etterpå og holdes utenfor diagnoseutdata.
- Dango holder oversikt over minnet terminalene, editorene, agenttidslinjene og bildene bruker, og frigjør ved minnemangel data fra faner som ikke har vært synlige på en stund, uten å røre historikk, scrollback, markeringer eller ulagret tekst.

## Sikkerhet
- Tilliten til et prosjekt følger nå mappen en lenke peker til: en lenke som flyttes til en annen mappe, kontrolleres på nytt, og en uleselig tillitsfil blokkerer endringer i stedet for å bli overskrevet.

## Dango Server
- Forespørsler til agenter får alltid svar: en mislykket start, en krasj i en forespørsel eller en tapt tilkobling avslutter de ventende forespørslene med en tydelig grunn, en ny prosess tar over, og ingen kommando kjøres to ganger; køen har begrenset størrelse og har alltid plass til å stoppe en økt.

## iPhone
- En tråd regnes som i arbeid mens bakgrunnsagentene dens kjører, også etter at dens eget svar er ferdig.
- CI-kjøringer og jobber som ble hoppet over, avbrutt eller avsluttet uten resultat, vises som det i grått i stedet for som vellykket, og en jobb som ble hoppet over, sier at den ikke har noen logg, i stedet for å påstå at repositoryet ikke finnes.
- Utkast i Software Factory kan vises, redigeres, startes og forkastes på iPhonen; en åpen utkastfane tar inn endringene fra iPhonen, og iPhonen kobler til en omstartet tjener i stedet for den utdaterte.
