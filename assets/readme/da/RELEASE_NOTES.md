## Fjernarbejdsområder
- “Fjerncomputer…” under “+” i panelet Arbejdsområder åbner et arbejdsområde på en anden maskine via SSH ved siden af dine mapper. Terminaler og AI-agenter kører dér; dets række viser konto, mappe og forbindelse, og lokalmenuen tilbyder “Forbind igen”, “Frakobl” og “Rediger forbindelse…”. Efter en genstart forbinder det igen.
- Arkivlisten, søgning, “Åbn hurtigt” og eksemplet arbejder på en skrivebeskyttet kopi af arkiverne, der følger serveren. Det at gemme, oprette, omdøbe og slette sker på serveren.
- Git kører på serveren: status, stage, commit, kassér, stash og push med ændringsmærkerne i editoren.
- Sprogservere kører på denne Mac på kopien uden at starte noget, som projektet konfigurerer. Tests, Prettier, Docker, viderestillede porte, CI og kontrolpunkter kører på serveren, når du har valgt “Kør på serveren”.
- Debuggeren kører sin adapter på serveren til Go, Node.js, Python og Rust (Rust kræver LLDB dér); brudpunkter sættes og rammes i kopiens arkiver.

## Arbejdsområder
- Et arbejdsområdes prik i panelet Arbejdsområder følger straks dets agenter.
