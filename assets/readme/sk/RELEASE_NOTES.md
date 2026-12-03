## Vzdialené pracovné priestory
- „Vzdialený počítač…“ pod „+“ v paneli Pracovné priestory otvorí pracovný priestor na inom počítači cez SSH, vedľa vašich priečinkov. Terminály a AI agenti bežia tam; jeho riadok ukazuje účet, priečinok a pripojenie a jeho kontextová ponuka ponúka „Znova pripojiť“, „Odpojiť“ a „Upraviť pripojenie…“. Po reštarte sa znova pripojí.
- Zoznam súborov, vyhľadávanie, „Rýchlo otvoriť“ a náhľad pracujú s kópiou súborov len na čítanie, ktorá sleduje server. Ukladanie, vytváranie, premenovanie a mazanie prebieha na serveri.
- Git beží na serveri: stav, príprava na commit, commit, zahodenie, stash a push, so značkami zmien v editore.
- Jazykové servery bežia na tomto Macu nad kópiou bez toho, aby spúšťali čokoľvek, čo projekt konfiguruje. Testy, Prettier, Docker, presmerované porty, CI a kontrolné body bežia na serveri, len čo zvolíte „Spustiť na serveri“.
- Ladiaci program spúšťa svoj adaptér na serveri pre Go, Node.js, Python a Rust (Rust tam potrebuje LLDB); body prerušenia sa nastavujú a zasahujú v súboroch kópie.

## Pracovné priestory
- Bodka pracovného priestoru v paneli Pracovné priestory hneď sleduje jeho agentov.
