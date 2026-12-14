## Editor
- Prettier endrer bare teksten din når det har lest hele filen og svart fullstendig; ellers forblir teksten som den var, og Dango forteller deg hvorfor. Formateringen beregnes i bakgrunnen og brukes som ett angre-trinn, og det du skriver i mellomtiden, blir aldri overskrevet.
- Formatering av en stor fil og angring av et navnebytte på tvers av filer bruker mye mindre minne: Å formatere en fil på 6 MB krever på det meste omtrent en tredjedel mindre.
- Diagnostikk, semantiske farger og disposisjonen holder tritt med skrivingen i begynnelsen av en stor fil, uten å flytte hver markering én etter én.
- Erstatt i prosjekt og språktjeneres endringer på tvers av filer slår opp filene sine utenfor hovedtråden og kontrollerer på nytt før de brukes at hver fil er uendret og mappen fremdeles er en du stoler på, slik at du kan fortsette å skrive, og ulagrede endringer beholdes.

## Agenter og terminaler
- Mens en agent strømmer, en terminal skriver ut og diagnostikk kommer inn, går tastetrykkene og klikkene dine først; oppdateringene i bakgrunnen venter høyst noen få bilder og kommer seg fortsatt videre.
- Lukkede editorer, KI-faner og terminaler frigjør minnet sitt med én gang, og agentenes tidslinjer og terminalens kopieringsmodus beholder ikke lenger en ekstra kopi av det de viser.

## Docker, Git og Prettier
- Utdata som er kuttet av eller større enn grensen, regnes som en feil i stedet for en delvis suksess, og et program som holder utdataene sine åpne, stoppes ved fristen.

## Innstillinger
- En endret innstilling gjelder så snart den er lagret; mislykkes lagringen, blir den forrige verdien stående overalt.

## Dango Server
- Meldinger mellom Dango og tjeneren og terminalutdata er begrenset etter størrelse og ikke bare etter antall, så en treg tilkobling ikke kan fylle minnet, og å stoppe en økt kommer alltid gjennom.
- For hver type forespørsel er det uttrykkelig bestemt om den kan komme over nettverket.

## iPhone
- Tillatelsesforespørsler fra Claude-økter kan besvares på iPhone med alle valgene kortet tilbyr, for eksempel å tillate en kommando for hele økten, også før agenten har gitt økten sin et navn.
