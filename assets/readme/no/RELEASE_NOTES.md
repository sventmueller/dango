## Linux-tjener
- En Linux-tjener gir nå iPhonen alt en Mac gir, også mens Macen er av: Git-status, differ, commit og push, bla gjennom, forhåndsvise, opprette og lagre filer, CI-kjøringer med logger, omstart og retting, alle agenter som er installert på verten i stedet for tre faste, og Software Factory.
- iPhonen sier fra når en agent på en Linux-tjener er ferdig, en arbeidsordre venter på deg eller en pipeline har mislyktes, og ber deg der om tillatelser for en agent.
- Git, CI og Software Factory på en Linux-tjener bruker vertens egne påloggingsopplysninger (gh, glab eller miljøvariabler); ingenting hentes fra Macen din.
- Software Factory på en Linux-tjener kjører kontrollpunktene sine og agentenes kommandoer i en bubblewrap-sandkasse. Uten en fungerende bubblewrap forblir den av, og iPhonen forteller hvorfor.
- På Linux 6.12 og nyere blokkerer sandkassen også tilkoblinger til abstrakte sockets og signaler til prosesser utenfor den, og holder påloggingsfiler skjult som først opprettes etter starten.

## iPhone
- Arbeidsområder på en Linux-tjener vises ikke lenger to ganger mens Macen har dem åpne.
