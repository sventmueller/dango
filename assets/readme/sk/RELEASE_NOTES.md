## Dango Server
- Terminály, relácie agentov, Software Factory a prepojenie s iPhonom teraz bežia v Dango Server, aplikácii na pozadí s vlastnou ikonou v lište s ponukami. Zatvorenie Danga ich už neukončí: keď Dango znova otvoríte, tie isté terminály a vlákna pokračujú. Server ukončíte z jeho ikony v lište s ponukami a predtým sa spýta, ak bežia agenti, terminály s agentmi alebo zákazky.
- Nová stránka nastavení „Server“ ukazuje, odkedy server beží, jeho verziu a pripojené Macy a iPhony, a ponúka spustenie po prihlásení, reštart, ukončenie a log.
- Ďalšie zariadenia sa pripájajú priamo cez sieť, napríklad cez Tailscale alebo tunel ssh, potom čo ich raz spárujete šesťmiestnym kódom; každé spojenie je šifrované a každé spárované zariadenie sa dá odstrániť.
- Programy v termináli teraz bežia pod „Dango Server“, preto sa macOS znova spýta na povolenia, ktoré ste udelili Dangu.

## Vzdialené pracovné priestory
- Na hostiteľovi s nainštalovaným serverom Danga bežia terminály a agenti priamo na hostiteľovi: pokračujú, keď sa spojenie preruší, a sú opäť k dispozícii, keď sa znova pripojíte. Dango sa pripája priamo cez sieť, keď sa dá, a inak cez ssh.
- Server s Linuxom sa zobrazí na iPhone cez iCloud, aj keď je váš Mac vypnutý; Mac ho sám spáruje, keď sa nabudúce pripojí.

## iPhone
- Agenti a terminály zostávajú viditeľné a dá sa na ne odpovedať, aj keď je Dango na Macu zatvorené, a „Nové AI vlákno“ spustí reláciu na serveri.

## Mac
- Okno nastavení sa zväčšuje a zmenšuje s veľkosťou textu rozhrania a jeho riadok sa teraz volá „Rozhranie“.
- Aktualizácie sťahujú iba to, čo sa zmenilo od jednej z posledných troch verzií, a obraz disku je menší.
