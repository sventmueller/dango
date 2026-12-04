## Software Factory
- ”Ny arbetsorder…” öppnar en utkastflik i stället för ett litet ark. Du beskriver målet i samma skrivfält som i AI-fliken, med Markdown, och kan dra in eller klistra in filer, bilder och text; appen sparar kopior av dem med arbetsordern och kontrollerar textbilagor efter hemligheter innan den startar.
- Välj förloppet själv: med ”Med planering” skriver en planerare specifikationen först, ”Direkt” börjar bygga med en gång.
- Med planering kan planeraren ställa frågor till dig, som du besvarar i fliken, eller dela upp ett stort mål i två till åtta delordrar. Du kan slå ihop, släppa eller kommentera dem innan de skapas; en delorder som beror på en annan väntar tills den har tagits över och startar sedan på det nya läget.
- Arbetsorderns flik visar vad som händer just nu: omgången, tiden, kostnaden och de senaste verktygsanropen. Frågor från byggaren visar sin text med ett svarsfält, behörighetsförfrågningar visar kommandot med ”Tillåt” och ”Neka”.
- Du granskar diffen i själva fliken: godkänn eller förkasta varje ändringsblock, markera filer som visade och se granskarens fynd bredvid deras ändringsblock.
- Testrapporten har två nivåer: först kriterierna, de godkända kontrollerna och kostnaden, allt annat under ”Detaljer”.
- Ett projekt utan bekräftade kontrollkommandon börjar med en konfigurering som hittar dem, låter dig välja vad som kopieras med och gör en provkörning i ett eget worktree; bara en grön provkörning bekräftar konfigureringen.
- Tydligare namn: ”Testrapport”, ”Kontroller”, ”Tillåtna sökvägar” och ”Hjälpare”. Den tomma översikten förklarar en arbetsorders fyra steg.

## AI-flik
- I Claude-flikar flyttas en underagent eller ett skalkommando som körs längre än 10 sekunder till bakgrunden, så att konversationen fortsätter medan den arbetar.
- Länken till bakgrundsarbetet visas bara i Claude-flikar, de enda där den gör något.
- Ett Codex-kommando som sandlådan nekar visas nu som ett eget kommandokort, även när Codex körde det från ett skript.
- Med ett Claude-abonnemang visar en rensad konversation inte längre kostnader i dollar.

## Arbetsytor
- En arbetsytas välkomstflik är projektets startsida: dess namn, sökväg, gren, ändrade filer och CI-status, ”Kom igång” med ny AI-tråd, terminal, ”Öppna snabbt…” och arbetsorder, och ”Fortsätt” med mappens senaste agentsessioner.
- Vid start visas fönstret efter en halv sekund, även med många arbetsytor: arbetsytorna utanför skärmen kommer tillbaka strax efter.
- Markeringen i listan över arbetsytor förblir grå när listan har tangentbordsfokus.

## Redigerare
- Infällda tips från rust-analyzer visas så snart den har läst in projektet, utan att du först behöver rulla eller skriva.
