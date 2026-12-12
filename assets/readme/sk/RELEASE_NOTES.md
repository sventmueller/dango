## Server s Linuxom
- Server s Linuxom teraz ponúka iPhonu všetko, čo Mac, aj keď je váš Mac vypnutý: stav Gitu, diffy, commit a push, prehliadanie, náhľad, vytváranie a ukladanie súborov, spustenia CI s ich logmi, reštart a opravu, každého agenta nainštalovaného na hostiteľovi namiesto troch pevne daných a Software Factory.
- iPhone vám oznámi, keď agent na serveri s Linuxom skončí, čaká na vás zákazka alebo zlyhá pipeline, a pýta sa vás tam na povolenia agenta.
- Git, CI a Software Factory na serveri s Linuxom používajú vlastné prihlasovacie údaje hostiteľa (gh, glab alebo premenné prostredia); z vášho Macu sa nič nepreberá.
- Software Factory na serveri s Linuxom spúšťa svoje kontroly a príkazy agentov v sandboxe bubblewrap. Bez funkčného bubblewrapu zostane vypnutá a iPhone povie prečo.
- Od Linuxu 6.12 sandbox navyše blokuje spojenia s abstraktnými socketmi a signály procesom mimo neho a skrýva súbory s prihlasovacími údajmi, ktoré vzniknú až po spustení.

## iPhone
- Pracovné priestory servera s Linuxom sa už nezobrazujú dvakrát, kým ich máte otvorené na Macu.
