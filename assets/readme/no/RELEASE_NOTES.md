## Dango Server
- Terminaler, agentøkter, Software Factory og iPhone-tilkoblingen kjører nå i Dango Server, en bakgrunnsapp med eget symbol i menylinjen. Å lukke Dango avslutter dem ikke lenger: Åpne Dango igjen, så fortsetter de samme terminalene og trådene. Du avslutter tjeneren fra symbolet i menylinjen, og den spør først så lenge agenter, terminaler med agenter eller arbeidsordrer kjører.
- Den nye innstillingssiden «Tjener» viser siden når tjeneren har kjørt, versjonen og tilkoblede Maccer og iPhoner, og tilbyr start ved pålogging, omstart, avslutning og loggen.
- Andre enheter kobler seg direkte til over nettverket, for eksempel via Tailscale eller en ssh-tunnel, etter at du har paret dem én gang med en sekssifret kode; hver tilkobling er kryptert, og hver paret enhet kan fjernes.
- Terminalprogrammer kjører nå under «Dango Server», så macOS spør på nytt om tillatelser du har gitt Dango.

## Eksterne arbeidsområder
- På en vert med Dangos tjener installert kjører terminaler og agenter på selve verten: De fortsetter når tilkoblingen brytes, og er der igjen når du kobler til på nytt. Dango kobler seg direkte til over nettverket når det går, og ellers over ssh.
- En Linux-tjener vises på iPhonen via iCloud selv mens Macen er av; Macen parer den selv neste gang den kobler seg til.
- På en Linux-vert uten tjeneren tilbyr Dango å installere den med ett klikk: Den har med seg tjeneren for x86_64 og arm64, starter den med systemd ved pålogging og holder den på Dangos versjon. «Dango-tjener…» i arbeidsområdets meny installerer eller fjerner den.

## iPhone
- Agenter og terminaler forblir synlige og kan besvares mens Dango er lukket på Macen, og «Ny KI-tråd» starter økten på tjeneren.
- Direkte tjenere settes nå opp i appens innstillinger i stedet for med en egen knapp i listen.

## Mac
- Innstillingsvinduet vokser og krymper med tekststørrelsen i grensesnittet, og raden heter nå «Grensesnitt».
- Oppdateringer laster bare ned det som er endret siden en av de tre siste versjonene, og diskbildet er mindre.
- Bytte av arbeidsområde i fullskjerm etterlater ikke lenger vinduet frosset bak et stillbilde.
- Kontoelementet i verktøylinjen viser en person i stedet for femtimersmåleren.
- Loggmappen tar vare på hver diagnoserapport i app.log.
