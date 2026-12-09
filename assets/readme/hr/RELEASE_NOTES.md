## Claude računi
- Novi izbornik “Claude račun” u alatnoj traci prebacuje između vaše vlastite prijave u Claude, dodatnih Claude pretplata i API ključeva iz Claude Consolea. Nove sesije i radni nalozi rade s odabranim računom, dok oni koji već rade zadržavaju svoj; tako pretplata i API ključ rade jedno uz drugo, a razgovor se nastavlja pod drugim računom kad se dosegne ograničenje.
- Dodatna pretplata prijavljuje se u terminalu naredbom `claude auth login`, a Dango nikad ne vidi prijavu; ona s vašim vlastitim računom dijeli postavke, vještine, dodatke, CLAUDE.md i povijest. API ključevi ostaju u privjesku ključeva ovog Maca i idu samo Claudeu.
- Izbornik prikazuje petosatno i tjedno ograničenje svake pretplate, očitano bez trošenja ičega od njih, a ikona u alatnoj traci prikazuje petosatno ograničenje aktivnog računa kao mjerač.

## Radni prostori
- Prebacivanje radnih prostora u prozoru višestruko je brže: radni prostor drži svoje kartice zajedno dok nije vidljiv i vraća se odmah umjesto da se ponovno gradi karticu po karticu.
