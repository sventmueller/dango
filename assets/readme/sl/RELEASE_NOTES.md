## Dango Server
- Terminali, seje agentov, Software Factory in povezava z iPhonom zdaj tečejo v Dango Server, aplikaciji v ozadju z lastno ikono v menijski vrstici. Zapiranje Danga jih ne konča več: znova odprite Dango in isti terminali in niti tečejo naprej. Strežnik zaprete prek njegove ikone v menijski vrstici, ta pa najprej vpraša, dokler tečejo agenti, terminali z agenti ali delovni nalogi.
- Nova stran nastavitev »Strežnik« prikaže, od kdaj strežnik teče, njegovo različico ter povezane Mace in iPhone, in ponuja zagon ob prijavi, ponovni zagon, zapiranje in dnevnik.
- Druge naprave se povežejo neposredno prek omrežja, na primer prek Tailscale ali tunela ssh, potem ko ste jih enkrat seznanili s šestmestno kodo; vsaka povezava je šifrirana, vsako seznanjeno napravo pa je mogoče odstraniti.
- Programi v terminalu zdaj tečejo pod »Dango Server«, zato macOS znova vpraša za dovoljenja, ki ste jih dali Dangu.

## Oddaljeni delovni prostori
- Na gostitelju z nameščenim Dangovim strežnikom terminali in agenti tečejo na samem gostitelju: tečejo naprej, ko se povezava prekine, in so spet tam, ko se znova povežete. Dango se poveže neposredno prek omrežja, kadar lahko, sicer pa prek ssh.
- Strežnik z Linuxom se prek iClouda prikaže na iPhonu, tudi ko je vaš Mac izklopljen; Mac ga sam seznani, ko se naslednjič poveže.
- Na gostitelju z Linuxom brez strežnika Dango ponudi, da ga namesti z enim klikom: prinese strežnik za x86_64 in arm64, ga ob prijavi zažene s systemd in ga ohranja na Dangovi različici. »Strežnik Dango …« v meniju delovnega prostora ga namesti ali odstrani.

## iPhone
- Agenti in terminali ostanejo vidni in nanje je mogoče odgovarjati, medtem ko je Dango na Macu zaprt, »Nova nit AI« pa zažene sejo na strežniku.
- Neposredne strežnike zdaj nastavite v nastavitvah aplikacije namesto s posebnim gumbom na seznamu.

## Mac
- Okno nastavitev raste in se krči z velikostjo besedila vmesnika, njegova vrstica pa se zdaj imenuje »Vmesnik«.
- Posodobitve prenesejo samo tisto, kar se je spremenilo od ene od zadnjih treh različic, slika diska pa je manjša.
- Preklapljanje delovnih prostorov v celozaslonskem načinu ne pusti več okna zamrznjenega za mirujočo sliko.
- Element računov v orodni vrstici prikazuje osebo namesto merilnika petih ur.
- Mapa dnevnikov hrani vsako diagnostično poročilo v app.log.
