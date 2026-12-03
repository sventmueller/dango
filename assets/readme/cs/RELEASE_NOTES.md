## Vzdálené pracovní prostory
- „Vzdálený počítač…“ pod „+“ v podokně Pracovní prostory otevře pracovní prostor na jiném počítači přes SSH, vedle vašich složek. Terminály a agenti AI běží tam; jeho řádek ukazuje účet, složku a připojení a jeho kontextová nabídka nabízí „Znovu připojit“, „Odpojit“ a „Upravit připojení…“. Po restartu se znovu připojí.
- Seznam souborů, hledání, „Rychle otevřít“ a náhled pracují s kopií souborů jen pro čtení, která sleduje server. Ukládání, vytváření, přejmenování a mazání probíhá na serveru.
- Git běží na serveru: stav, příprava k commitu, commit, zahození, stash a push, se značkami změn v editoru.
- Jazykové servery běží na tomto Macu nad kopií, aniž by spouštěly cokoli, co projekt konfiguruje. Testy, Prettier, Docker, přesměrované porty, CI a kontrolní body běží na serveru, jakmile zvolíte „Spustit na serveru“.
- Ladicí program spouští svůj adaptér na serveru pro Go, Node.js, Python a Rust (Rust tam potřebuje LLDB); zarážky se nastavují a zasahují v souborech kopie.

## Pracovní prostory
- Tečka pracovního prostoru v podokně Pracovní prostory ihned sleduje jeho agenty.
