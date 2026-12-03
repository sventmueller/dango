## Eksterne arbeidsområder
- «Ekstern datamaskin…» under «+» i Arbeidsområder-panelet åpner et arbeidsområde på en annen maskin over SSH, ved siden av mappene dine. Terminaler og KI-agenter kjører der; raden viser konto, mappe og tilkobling, og lokalmenyen tilbyr «Koble til på nytt», «Koble fra» og «Rediger tilkobling…». Etter en omstart kobler det seg til igjen.
- Fillisten, søk, «Åpne raskt» og forhåndsvisningen jobber på en skrivebeskyttet kopi av filene som følger tjeneren. Lagring, oppretting, endring av navn og sletting skjer på tjeneren.
- Git kjører på tjeneren: status, stage, commit, forkast, stash og push, med endringsmerkene i editoren.
- Språktjenere kjører på denne Macen på kopien, uten å starte noe prosjektet konfigurerer. Tester, Prettier, Docker, videresendte porter, CI og sjekkpunkter kjører på tjeneren så snart du har valgt «Kjør på tjeneren».
- Feilsøkeren kjører adapteren sin på tjeneren for Go, Node.js, Python og Rust (Rust trenger LLDB der); brytepunkter settes og treffes i kopiens filer.

## Arbeidsområder
- Prikken til et arbeidsområde i Arbeidsområder-panelet følger agentene med en gang.
