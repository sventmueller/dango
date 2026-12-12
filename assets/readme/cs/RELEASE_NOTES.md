## Server s Linuxem
- Server s Linuxem teď iPhonu nabízí vše, co nabízí Mac, i když je tvůj Mac vypnutý: stav Gitu, diffy, commit a push, procházení, náhled, vytváření a ukládání souborů, běhy CI s jejich logy, restart a opravu, každého agenta nainstalovaného na hostiteli místo tří pevně daných a Software Factory.
- iPhone ti dá vědět, když agent na serveru s Linuxem skončí, na tebe čeká zakázka nebo selže pipeline, a ptá se tě tam na povolení agenta.
- Git, CI a Software Factory na serveru s Linuxem používají vlastní přihlašovací údaje hostitele (gh, glab nebo proměnné prostředí); z tvého Macu se nic nepřebírá.
- Software Factory na serveru s Linuxem spouští své kontroly a příkazy agentů v sandboxu bubblewrap. Bez funkčního bubblewrapu zůstane vypnutá a iPhone řekne proč.
- Od Linuxu 6.12 sandbox navíc blokuje spojení s abstraktními sockety a signály procesům mimo něj a skrývá soubory s přihlašovacími údaji, které vzniknou až po spuštění.

## iPhone
- Pracovní prostory serveru s Linuxem se už nezobrazují dvakrát, zatímco je tvůj Mac má otevřené.
