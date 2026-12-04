## Software Factory
- „Novi radni nalog…” otvara karticu skice umjesto malog lista. Cilj opisujete u istom polju za unos kao u AI kartici, s Markdownom, i možete uvući ili zalijepiti datoteke, slike i tekst; aplikacija čuva njihove kopije uz radni nalog i prije početka provjerava tekstualne privitke na tajne.
- Tijek birate sami: uz „S planiranjem” planer najprije piše specifikaciju, „Izravno” odmah počinje s izradom.
- S planiranjem vam planer može postavljati pitanja na koja odgovarate u kartici ili velik cilj podijeliti na dva do osam podnaloga. Prije nego što nastanu, možete ih spojiti, odbaciti ili komentirati; podnalog koji ovisi o drugome čeka dok taj ne bude preuzet, a zatim počinje na novom stanju.
- Kartica radnog naloga pokazuje što se upravo događa: krug, vrijeme, trošak i posljednje pozive alata. Pitanja izvođača prikazuju svoj tekst s poljem za odgovor, zahtjevi za dozvolu prikazuju naredbu s „Dozvoli” i „Odbij”.
- Diff pregledavate u samoj kartici: prihvatite ili odbacite svaki blok, označite datoteke kao pregledane i vidite nalaze recenzenta uz njihov blok.
- Izvješće o provjeri ima dvije razine: najprije kriteriji, prođene provjere i trošak, sve ostalo pod „Detalji”.
- Projekt bez potvrđenih naredbi provjere počinje postavljanjem koje ih prepoznaje, dopušta vam da odaberete što se još kopira te izvodi probno pokretanje u vlastitom worktreeju; samo zeleno probno pokretanje potvrđuje postavljanje.
- Jasniji nazivi: „Izvješće o provjeri”, „Provjere”, „Dopuštene putanje” i „Pomoćnik”. Prazan pregled objašnjava četiri koraka radnog naloga.

## AI kartica
- U Claude karticama podagent ili naredba ljuske koja traje dulje od 10 sekundi prelazi u pozadinu, pa se razgovor nastavlja dok ona radi.
- Poveznica na rad u pozadini prikazuje se samo u Claude karticama, jedinima u kojima nešto čini.
- Codex naredba koju sandbox odbije sada se prikazuje kao zasebna kartica naredbe, i kad ju je Codex pokrenuo iz skripte.
- Uz Claude pretplatu očišćeni razgovor više ne prikazuje troškove u dolarima.

## Radni prostori
- Kartica dobrodošlice radnog prostora početna je stranica projekta: njegov naziv, putanja, grana, promijenjene datoteke i stanje CI-ja, „Početak” s novom AI niti, terminalom, Brzo otvori i radnim nalogom te „Nastavi” s najnovijim sesijama agenata iz mape.
- Prozor se pri pokretanju prikazuje nakon pola sekunde, i s mnogo radnih prostora: radni prostori izvan zaslona vraćaju se odmah nakon toga.
- Odabir na popisu radnih prostora ostaje siv kad popis ima fokus tipkovnice.

## Uređivač
- Umetnuti savjeti rust-analyzera pojavljuju se čim učita projekt, bez prethodnog pomicanja ili tipkanja.
