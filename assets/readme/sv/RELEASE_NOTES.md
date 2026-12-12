## Dango Server
- Terminaler, agentsessioner, Software Factory och anslutningen till iPhone körs nu i Dango Server, en bakgrundsapp med en egen symbol i menyraden. Att stänga Dango avslutar dem inte längre: öppna Dango igen så fortsätter samma terminaler och trådar. Du avslutar servern från dess symbol i menyraden, och den frågar först så länge agenter, terminaler med agenter eller arbetsordrar körs.
- Den nya inställningssidan ”Server” visar sedan när servern körs, dess version och de anslutna Mac-datorerna och iPhone-enheterna, och erbjuder start vid inloggning, omstart, avslutning och loggen.
- Andra enheter ansluter direkt över nätverket, till exempel via Tailscale eller en ssh-tunnel, efter att du har parkopplat dem en gång med en sexsiffrig kod; varje anslutning är krypterad, och varje parkopplad enhet kan tas bort.
- Terminalprogram körs nu under ”Dango Server”, så macOS frågar en gång till om behörigheter som du har gett Dango.

## Fjärrarbetsytor
- På en värd med Dangos server installerad körs terminaler och agenter på själva värden: de fortsätter när anslutningen bryts och finns där igen när du ansluter på nytt. Dango ansluter direkt över nätverket när det går och annars över ssh.
- En Linux-server visas på iPhone via iCloud även när din Mac är avstängd; Macen parkopplar den själv nästa gång den ansluter.
- På en Linux-värd utan servern erbjuder Dango att installera den med ett klick: den har med sig servern för x86_64 och arm64, startar den med systemd vid inloggning och håller den på Dangos version. ”Dango-server…” i arbetsytans meny installerar eller tar bort den.

## iPhone
- Agenter och terminaler förblir synliga och går att besvara medan Dango är stängt på Macen, och ”Ny AI-tråd” startar sessionen på servern.
- Direkta servrar ställer du nu in i appens inställningar i stället för via en egen knapp i listan.

## Mac
- Inställningsfönstret växer och krymper med gränssnittets textstorlek, och dess rad heter nu ”Gränssnitt”.
- Uppdateringar laddar bara ned det som har ändrats sedan någon av de tre senaste versionerna, och skivavbilden är mindre.
- Att byta arbetsyta i helskärm lämnar inte längre fönstret fryst bakom en stillbild.
- Kontoobjektet i verktygsfältet visar en person i stället för femtimmarsmätaren.
- Loggmappen behåller varje diagnosrapport i app.log.
