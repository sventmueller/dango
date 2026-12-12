## Dango Server
- Terminali, sesije agenata, Software Factory i veza s iPhoneom sada rade u Dango Serveru, pozadinskoj aplikaciji s vlastitom ikonom u traci izbornika. Zatvaranje Danga ih više ne prekida: ponovno otvori Dango i isti terminali i niti nastavljaju. Poslužitelj zatvaraš putem njegove ikone u traci izbornika, a on prvo pita dok rade agenti, terminali s agentima ili radni nalozi.
- Nova stranica postavki “Poslužitelj” prikazuje otkad poslužitelj radi, njegovu verziju i povezane Mac i iPhone uređaje te nudi pokretanje pri prijavi, ponovno pokretanje, zatvaranje i zapisnik.
- Drugi uređaji povezuju se izravno preko mreže, na primjer putem Tailscalea ili ssh tunela, nakon što si ih jednom upario šesteroznamenkastim kodom; svaka veza je šifrirana, a svaki upareni uređaj može se ukloniti.
- Programi u terminalu sada rade pod “Dango Server”, pa macOS ponovno traži dopuštenja koja si dao Dangu.

## Udaljeni radni prostori
- Na hostu s instaliranim Dangovim poslužiteljem terminali i agenti rade na samom hostu: nastavljaju kad se veza prekine i ponovno su tu kad se ponovno povežeš. Dango se povezuje izravno preko mreže kad može, a inače preko ssh.
- Linux poslužitelj prikazuje se na iPhoneu putem iClouda čak i dok je tvoj Mac isključen; Mac ga sam upari sljedeći put kad se poveže.
- Na Linux hostu bez poslužitelja Dango nudi da ga instalira jednim klikom: donosi poslužitelj za x86_64 i arm64, pokreće ga putem systemd pri prijavi i drži ga na Dangovoj verziji. “Poslužitelj Dango…” u izborniku radnog prostora instalira ga ili uklanja.

## iPhone
- Agenti i terminali ostaju vidljivi i na njih se može odgovarati dok je Dango zatvoren na Macu, a “Nova AI nit” pokreće sesiju na poslužitelju.
- Izravne poslužitelje sada postavljaš u postavkama aplikacije umjesto zasebnim gumbom na popisu.

## Mac
- Prozor postavki raste i smanjuje se s veličinom teksta sučelja, a njegov se redak sada zove “Sučelje”.
- Ažuriranja preuzimaju samo ono što se promijenilo od jedne od posljednje tri verzije, a slika diska je manja.
- Prebacivanje radnih prostora preko cijelog zaslona više ne ostavlja prozor zamrznut iza nepomične slike.
- Stavka računa u alatnoj traci prikazuje osobu umjesto mjerača od pet sati.
- Mapa zapisnika čuva svako dijagnostičko izvješće u app.log.
