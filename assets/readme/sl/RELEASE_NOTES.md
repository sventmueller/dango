## Strežnik z Linuxom
- Strežnik z Linuxom zdaj iPhonu ponuja vse, kar ponuja Mac, tudi ko je vaš Mac izklopljen: stanje Gita, diffe, commit in push, brskanje, predogled, ustvarjanje in shranjevanje datotek, zagone CI z njihovimi dnevniki, ponovni zagon in popravilo, vsakega agenta, nameščenega na gostitelju, namesto treh fiksnih ter Software Factory.
- iPhone vas obvesti, ko agent na strežniku z Linuxom konča, ko vas čaka delovni nalog ali ko pipeline ne uspe, in vas tam vpraša za dovoljenja agenta.
- Git, CI in Software Factory na strežniku z Linuxom uporabljajo lastne poverilnice gostitelja (gh, glab ali spremenljivke okolja); z vašega Maca se ne prevzame nič.
- Software Factory na strežniku z Linuxom izvaja svoje kontrole in ukaze agentov v peskovniku bubblewrap. Brez delujočega bubblewrapa ostane izklopljen, iPhone pa pove, zakaj.
- Od Linuxa 6.12 naprej peskovnik blokira tudi povezave z abstraktnimi vtičnicami in signale procesom zunaj njega ter skriva datoteke s poverilnicami, ki nastanejo šele po zagonu.

## iPhone
- Delovni prostori strežnika z Linuxom se ne prikažejo več dvakrat, medtem ko jih imate odprte na Macu.
