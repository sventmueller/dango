## Urejevalnik
- Besedilo, ki ga vnesete med shranjevanjem datoteke, se po sesutju ne more več izgubiti: kopija za obnovitev se odstrani šele, ko je dokument res shranjen, starejše opravilo kopiranja pa ne more izbrisati novejše kopije niti vrniti odstranjene.
- Shranjevanje se vedno konča: ko je disk zaseden ali nedosegljiv, Dango omejen čas poskuša znova, ne da bi zamrznil, nato vam pove, zakaj, in obdrži neshranjene spremembe v urejevalniku, namesto da bi obvisel ali sporočil uspeh.
- Odpiranje in shranjevanje datotek imata prednost pred predogledi in vzdrževanjem v ozadju, zato počasen predogled Markdowna ali zasedena mapa ne zadržujeta več ⌘S; nastavitve in postavitve oken se pri zasedenem disku ne zapisujejo več v glavni niti.
- Pojdi na definicijo, Poišči uporabe in seznam simbolov pripravijo rezultate zunaj glavne niti, vsako vrstico poiščejo neposredno, namesto da bi datoteko prebrali znova, in prezrejo odgovore, ki prispejo, ko ste že tipkali ali zamenjali zavihek.
- Ko sprejmete predlog napovedovanja, se zamenja samo spremenjeni del dokumenta, preverjanje skrivnosti pred pošiljanjem besedila zunanjemu ponudniku pa zdaj velja natanko za poslano besedilo, tudi ko se datoteka znova odpre z drugo vsebino.

## Agenti
- Pripenjanje datotek sporočilu jih ne bere več v glavni niti; velike datoteke in izseki vrstic se preberejo le toliko, kolikor je treba, priponke pa ohranijo vrstni red ne glede na to, koliko časa potrebuje posamezna.
- Ključi API se preberejo iz verige ključev šele ob uporabi, namesto da bi ostali v pomnilniku vso sejo, nato se izbrišejo iz pomnilnika in izpustijo iz diagnostičnega izpisa.
- Dango spremlja, koliko pomnilnika zasedajo njegovi terminali, urejevalniki, poteki agentov in slike, ob pomanjkanju pomnilnika pa sprosti podatke zavihkov, ki nekaj časa niso bili vidni, ne da bi se dotaknil zgodovine, pomikanja nazaj, izbir ali neshranjenega besedila.

## Varnost
- Zaupanje v projekt zdaj sledi mapi, na katero kaže povezava: povezava, premaknjena v drugo mapo, se znova preveri, neberljiva datoteka zaupanja pa blokira spremembe, namesto da bi bila prepisana.

## Dango Server
- Zahteve agentom vedno dobijo odgovor: neuspel zagon, sesutje med zahtevo ali izgubljena povezava končajo čakajoče zahteve z jasnim razlogom, delo prevzame nov proces in noben ukaz se ne izvede dvakrat; čakalna vrsta ima omejeno velikost in vedno pusti prostor za ustavitev seje.

## iPhone
- Nit velja za dejavno, dokler tečejo njeni agenti v ozadju, tudi ko se je njen lastni odgovor že končal.
- Zagoni in jobi CI, ki so bili preskočeni, preklicani ali končani brez rezultata, so prikazani kot taki v sivi barvi namesto kot uspešni, preskočeni job pa pove, da nima dnevnika, namesto da bi trdil, da repozitorij ne obstaja.
- Osnutke Software Factory je mogoče na iPhonu prikazati, urejati, zagnati in zavreči; odprt zavihek osnutka sprejme spremembe z iPhona, iPhone pa se poveže s ponovno zagnanim strežnikom namesto z zastarelim.
