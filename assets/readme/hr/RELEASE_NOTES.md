## Linux poslužitelj
- Linux poslužitelj sada iPhoneu nudi sve što nudi Mac, i dok je tvoj Mac isključen: stanje Gita, diffove, commit i push, pregledavanje, pretpregled, stvaranje i spremanje datoteka, CI pokretanja s njihovim zapisnicima, ponovno pokretanje i popravak, svakog agenta instaliranog na hostu umjesto tri fiksna te Software Factory.
- iPhone ti javlja kad agent na Linux poslužitelju završi, kad te čeka radni nalog ili kad pipeline ne uspije, i ondje te pita za dozvole agenta.
- Git, CI i Software Factory na Linux poslužitelju koriste vlastite vjerodajnice hosta (gh, glab ili varijable okruženja); s tvojeg Maca ništa se ne preuzima.
- Software Factory na Linux poslužitelju izvodi svoje provjere i naredbe agenata u bubblewrap sandboxu. Bez ispravnog bubblewrapa ostaje isključen, a iPhone kaže zašto.
- Od Linuxa 6.12 sandbox uz to blokira veze s apstraktnim socketima i signale procesima izvan njega te skriva datoteke s vjerodajnicama koje nastanu tek nakon pokretanja.

## iPhone
- Radni prostori Linux poslužitelja više se ne prikazuju dvaput dok ih tvoj Mac ima otvorene.
