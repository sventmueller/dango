## Fjärrarbetsytor
- ”Fjärrdator…” under ”+” i panelen Arbetsytor öppnar en arbetsyta på en annan dator via SSH, bredvid dina mappar. Terminaler och AI-agenter körs där; dess rad visar konto, mapp och anslutning, och snabbmenyn erbjuder ”Anslut igen”, ”Koppla från” och ”Redigera anslutning…”. Efter en omstart ansluts den igen.
- Fillistan, sökningen, ”Öppna snabbt” och förhandsvisningen arbetar på en skrivskyddad kopia av filerna som följer servern. Att spara, skapa, byta namn och radera sker på servern.
- Git körs på servern: status, stagea, commit, förkasta, stash och push, med ändringsmarkeringarna i redigeraren.
- Språkservrar körs på den här Macen på kopian, utan att starta något som projektet konfigurerar. Tester, Prettier, Docker, vidarebefordrade portar, CI och kontrollpunkter körs på servern så snart du har valt ”Kör på servern”.
- Felsökaren kör sin adapter på servern för Go, Node.js, Python och Rust (Rust behöver LLDB där); brytpunkter sätts och nås i kopians filer.

## Arbetsytor
- En arbetsytas punkt i panelen Arbetsytor följer genast dess agenter.
