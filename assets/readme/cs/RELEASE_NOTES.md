## Dango Server
- Terminály, relace agentů, Software Factory a propojení s iPhonem nyní běží v Dango Server, aplikaci na pozadí s vlastní ikonou v řádku nabídek. Zavření Danga je už neukončí: když Dango znovu otevřeš, tytéž terminály a vlákna pokračují. Server ukončíš z jeho ikony v řádku nabídek a předtím se zeptá, pokud běží agenti, terminály s agenty nebo zakázky.
- Nová stránka nastavení „Server“ ukazuje, od kdy server běží, jeho verzi a připojené Macy a iPhony, a nabízí spuštění po přihlášení, restart, ukončení a log.
- Další zařízení se připojují přímo přes síť, například přes Tailscale nebo tunel ssh, poté co je jednou spáruješ šestimístným kódem; každé spojení je šifrované a každé spárované zařízení lze odebrat.
- Programy v terminálu teď běží pod „Dango Server“, a proto se macOS znovu zeptá na oprávnění, která jsi udělil Dangu.

## Vzdálené pracovní prostory
- Na hostiteli s nainstalovaným serverem Danga běží terminály a agenti přímo na hostiteli: pokračují, když se spojení přeruší, a jsou zase k dispozici, když se znovu připojíš. Dango se připojuje přímo přes síť, když to jde, a jinak přes ssh.
- Server s Linuxem se zobrazí na iPhonu přes iCloud, i když je tvůj Mac vypnutý; Mac ho sám spáruje, až se příště připojí.
- Na hostiteli s Linuxem bez serveru nabídne Dango jeho instalaci jedním kliknutím: přinese server pro x86_64 i arm64, spouští ho přes systemd po přihlášení a udržuje ho na verzi Danga. „Server Dango…“ v nabídce pracovního prostoru ho nainstaluje nebo odebere.

## iPhone
- Agenti a terminály zůstávají viditelné a lze na ně odpovídat, i když je Dango na Macu zavřené, a „Nové vlákno AI“ spustí relaci na serveru.
- Přímo dostupné servery teď nastavíš v nastavení aplikace místo samostatným tlačítkem v seznamu.

## Mac
- Okno nastavení se zvětšuje a zmenšuje s velikostí textu rozhraní a jeho řádek se nyní jmenuje „Rozhraní“.
- Aktualizace stahují jen to, co se změnilo od jedné z posledních tří verzí, a obraz disku je menší.
- Přepínání pracovních prostorů v režimu celé obrazovky už nenechá okno zamrzlé za statickým obrázkem.
- Položka účtů na panelu nástrojů ukazuje postavu místo pětihodinového ukazatele.
- Složka logů uchovává každou diagnostickou zprávu v app.log.
