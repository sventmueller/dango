## Dango Server
- Terminaler, agentsessioner, Software Factory og forbindelsen til iPhone kører nu i Dango Server, en baggrundsapp med sit eget symbol i menulinjen. Når du lukker Dango, stopper de ikke længere: Åbn Dango igen, så fortsætter de samme terminaler og tråde. Du afslutter serveren fra dens symbol i menulinjen, og den spørger først, mens agenter, terminaler med agenter eller arbejdsordrer kører.
- Den nye indstillingsside “Server” viser, siden hvornår serveren har kørt, dens version og de forbundne Mac’er og iPhones, og tilbyder start ved login, genstart, afslutning og loggen.
- Andre enheder forbinder direkte over netværket, for eksempel via Tailscale eller en ssh-tunnel, efter at du har parret dem én gang med en sekscifret kode; alle forbindelser er krypterede, og hver parret enhed kan fjernes.
- Terminalprogrammer kører nu under “Dango Server”, så macOS spørger igen om tilladelser, du har givet Dango.

## Fjernarbejdsområder
- På en vært med Dangos server installeret kører terminaler og agenter på selve værten: De fortsætter, når forbindelsen afbrydes, og er der igen, når du forbinder igen. Dango forbinder direkte over netværket, når det kan, og ellers over ssh.
- En Linux-server vises på iPhone via iCloud, selv mens din Mac er slukket; Mac’en parrer den selv, næste gang den forbinder.
- På en Linux-vært uden serveren tilbyder Dango at installere den med ét klik: Den medbringer serveren til x86_64 og arm64, starter den med systemd ved login og holder den på Dangos version. “Dango-server…” i arbejdsområdets menu installerer eller fjerner den.

## iPhone
- Agenter og terminaler forbliver synlige og kan besvares, mens Dango er lukket på Mac’en, og “Ny AI-tråd” starter sessionen på serveren.
- Direkte servere sætter du nu op i appens indstillinger i stedet for med en separat knap i listen.

## Mac
- Indstillingsvinduet vokser og krymper med brugerfladens tekststørrelse, og dets række hedder nu “Brugerflade”.
- Opdateringer henter kun det, der er ændret siden en af de seneste tre versioner, og diskbilledet er mindre.
- Skift af arbejdsområde i fuld skærm efterlader ikke længere vinduet frosset bag et stillbillede.
- Kontoelementet på værktøjslinjen viser en person i stedet for femtimersmåleren.
- Logmappen gemmer hver diagnoserapport i app.log.
