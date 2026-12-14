## Urednik
- Prettier mijenja vaš tekst samo kad je pročitao cijelu datoteku i odgovorio u potpunosti; inače tekst ostaje kakav je bio, a Dango vam kaže zašto. Formatiranje se izračunava u pozadini i primjenjuje kao jedan korak poništavanja, a ono što u međuvremenu utipkate nikad se ne prepisuje.
- Formatiranje velike datoteke i poništavanje preimenovanja u više datoteka zauzimaju mnogo manje memorije: formatiranje datoteke od 6 MB u vršnom trenutku treba otprilike trećinu manje.
- Dijagnostika, semantičke boje i struktura prate tipkanje na početku velike datoteke, bez pomicanja svake oznake zasebno.
- Zamjena u projektu i izmjene jezičnih poslužitelja u više datoteka traže svoje datoteke izvan glavne niti i prije primjene ponovno provjeravaju je li svaka datoteka nepromijenjena i je li njezina mapa i dalje pouzdana, pa možete nastaviti tipkati, a nespremljene promjene ostaju sačuvane.

## Agenti i terminali
- Dok agent streama, terminal ispisuje i stižu dijagnostike, vaše tipkanje i klikovi imaju prednost; ažuriranja u pozadini čekaju najviše nekoliko okvira i i dalje napreduju.
- Zatvoreni urednici, AI kartice i terminali odmah oslobađaju svoju memoriju, a tijekovi agenata i način kopiranja terminala više ne drže drugu kopiju onoga što prikazuju.

## Docker, Git i Prettier
- Skraćeni izlaz ili izlaz veći od svojeg ograničenja smatra se pogreškom umjesto djelomičnim uspjehom, a program koji drži svoj izlaz otvorenim zaustavlja se po isteku svojeg roka.

## Postavke
- Promijenjena postavka vrijedi čim je spremljena; ako spremanje ne uspije, posvuda ostaje dosadašnja vrijednost.

## Dango Server
- Poruke između Danga i poslužitelja te izlaz terminala ograničeni su ne samo brojem nego i veličinom, pa spora veza ne može napuniti memoriju, a zaustavljanje sesije uvijek prolazi.
- Za svaku vrstu zahtjeva izričito je određeno smije li stići preko mreže.

## iPhone
- Na zahtjeve za dozvolu iz Claude sesija može se odgovoriti s iPhonea svakom opcijom koju kartica nudi, primjerice dozvoliti naredbu za cijelu sesiju, i prije nego što agent imenuje svoju sesiju.
