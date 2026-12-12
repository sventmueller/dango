## Linux-server
- En Linux-server erbjuder nu iPhone allt som en Mac gör, även när din Mac är avstängd: Git-status, diffar, commit och push, bläddra bland, förhandsvisa, skapa och spara filer, CI-körningar med deras loggar, starta om och åtgärda, alla agenter som är installerade på värden i stället för tre fasta, och Software Factory.
- iPhone meddelar dig när en agent på en Linux-server är klar, en arbetsorder väntar på dig eller en pipeline har misslyckats, och frågar dig där om en agents behörigheter.
- Git, CI och Software Factory på en Linux-server använder värdens egna inloggningsuppgifter (gh, glab eller miljövariabler); ingenting hämtas från din Mac.
- Software Factory på en Linux-server kör sina kontroller och agenternas kommandon i en bubblewrap-sandlåda. Utan en fungerande bubblewrap förblir den avstängd, och iPhone säger varför.
- På Linux 6.12 och senare blockerar sandlådan också anslutningar till abstrakta socketar och signaler till processer utanför den, och håller inloggningsfiler dolda som skapas först efter starten.

## iPhone
- Arbetsytor på en Linux-server visas inte längre två gånger medan din Mac har dem öppna.
