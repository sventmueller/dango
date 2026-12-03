## Udaljeni radni prostori
- „Udaljeno računalo…” pod „+” u oknu Radni prostori otvara radni prostor na drugom računalu putem SSH-a, uz vaše mape. Terminali i AI agenti rade ondje; njegov redak prikazuje račun, mapu i vezu, a kontekstni izbornik nudi „Ponovno poveži”, „Odvoji” i „Uredi vezu…”. Nakon ponovnog pokretanja ponovno se povezuje.
- Popis datoteka, pretraga, „Brzo otvaranje” i pregled rade na kopiji datoteka samo za čitanje koja prati poslužitelj. Spremanje, stvaranje, preimenovanje i brisanje odvijaju se na poslužitelju.
- Git radi na poslužitelju: status, priprema, commit, odbacivanje, stash i push, s oznakama promjena u uređivaču.
- Jezični poslužitelji rade na ovom Macu nad kopijom, bez pokretanja ičega što projekt konfigurira. Testovi, Prettier, Docker, proslijeđeni portovi, CI i kontrolne točke rade na poslužitelju čim odaberete „Pokreni na poslužitelju”.
- Program za otklanjanje pogrešaka pokreće svoj adapter na poslužitelju za Go, Node.js, Python i Rust (Rust ondje treba LLDB); prekidne točke postavljaju se i aktiviraju u datotekama kopije.

## Radni prostori
- Točka radnog prostora u oknu Radni prostori odmah prati njegove agente.
