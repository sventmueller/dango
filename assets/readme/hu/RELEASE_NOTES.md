## Dango Server
- A terminálok, az ügynökök munkamenetei, a Software Factory és az iPhone-kapcsolat mostantól a Dango Serverben futnak, egy háttéralkalmazásban, amelynek saját ikonja van a menüsoron. A Dango bezárása már nem állítja le őket: nyisd meg újra a Dangót, és ugyanazok a terminálok és szálak folytatódnak. A szervert a menüsoron lévő ikonjáról lépteted ki, és előbb rákérdez, ha ügynökök, ügynököket futtató terminálok vagy munkarendelések futnak.
- Az új „Szerver” beállításoldal mutatja, mióta fut a szerver, a verzióját és a csatlakoztatott Maceket és iPhone-okat, és felkínálja az indítást bejelentkezéskor, az újraindítást, a kilépést és a naplót.
- Más eszközök közvetlenül a hálózaton keresztül csatlakoznak, például Tailscale-en vagy ssh-alagúton át, miután egyszer párosítottad őket egy hatjegyű kóddal; minden kapcsolat titkosított, és minden párosított eszköz eltávolítható.
- A terminálban futó programok mostantól a „Dango Server” alatt futnak, ezért a macOS újra elkéri azokat az engedélyeket, amelyeket a Dangónak megadtál.

## Távoli munkaterületek
- Olyan hoszton, amelyre a Dango szervere telepítve van, a terminálok és az ügynökök magán a hoszton futnak: tovább futnak, ha a kapcsolat megszakad, és újra ott vannak, amikor újracsatlakozol. A Dango közvetlenül a hálózaton csatlakozik, ha lehet, egyébként ssh-n keresztül.
- Egy Linux-szerver az iCloudon keresztül akkor is megjelenik az iPhone-on, amikor a Maced ki van kapcsolva; a Mac a következő csatlakozáskor magától párosítja.
- Olyan Linux-hoszton, amelyen nincs szerver, a Dango felajánlja, hogy egy kattintással telepíti: magával hozza a szervert x86_64-re és arm64-re, bejelentkezéskor systemd-vel indítja, és a Dango verzióján tartja. A munkaterület menüjében a „Dango szerver…” telepíti vagy eltávolítja.

## iPhone
- Az ügynökök és a terminálok láthatók maradnak és válaszolni lehet nekik, amíg a Dango be van zárva a Macen, az „Új AI-szál” pedig a szerveren indítja el a munkamenetet.
- A közvetlen szervereket mostantól az alkalmazás beállításaiban állítod be, nem egy külön gombbal a listában.

## Mac
- A beállítások ablaka a felület szövegméretével együtt nő és zsugorodik, a sora pedig mostantól „Felület” nevet visel.
- A frissítések csak azt töltik le, ami a legutóbbi három verzió valamelyike óta megváltozott, és a lemezkép kisebb.
- A munkaterületek váltása teljes képernyőn már nem hagyja befagyva az ablakot egy állókép mögött.
- Az eszközsoron a fiókok eleme egy személyt mutat az ötórás mérő helyett.
- A naplómappa minden diagnosztikai jelentést megőriz az app.log fájlban.
