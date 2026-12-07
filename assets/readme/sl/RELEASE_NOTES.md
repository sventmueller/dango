## Urejevalnik
- Shift-Tab zmanjša zamik vrstic, ki se jih dotakne, za eno raven, ohrani izbiro celih vrstic in se razveljavi v enem koraku, tako kot Tab; prazne vrstice v izbiri ostanejo nespremenjene, zato Shift-Tab izniči Tab.
- Enter zamakne za besedami, ki odprejo blok, besede, ki ga zaprejo, pa se vrnejo na globino njegovega začetka; v Pythonu se vrstica za `return`, `pass`, `raise`, `break` ali `continue` vrne za eno raven nazaj.
- CSS, SCSS in Less so v celoti obarvani: selektorji, lastnosti, vrednosti, enote in pravila @ kot `@font-face`. Lua prevzame barve od svojega jezikovnega strežnika, kjer ga ne obarva noben lekser.
- Oblikovanje z jezikovnim strežnikom ali s Prettierjem projekta pusti kazalec in izbiro na znakih, ki jih ne spremeni, in ohrani prelom vrstice na koncu datoteke; »Oblikuj dokument« in »Preimenuj« sta na voljo le tam, kjer ju strežnik ali Prettier zmore.
- Datoteka se odpre s kazalcem na začetku; datoteka v kodiranju Latin-1 pove, zakaj se odpre samo za branje; vrstica za datoteko, spremenjeno ali izbrisano zunaj aplikacije Dango, obdrži gumbe ob desnem robu.
- Tipkanje na več kazalcih se razveljavi tako kot tipkanje na enem, dvojni presledek v kodi se ne spremeni več v piko, ⌥⇧F pa oblikuje dokument, namesto da bi natipkal »Ï«.
- Blame na koncu vrstice se prikaže takoj, ko pride tja kazalec, ne šele po urejanju vrstice, v omejenem načinu pa so barve sintakse prikazane takoj.
- Predogled Markdowna po »Pojdi na definicijo« prikaže ves dokument, ne le njegovega naslova.

## Jezikovni strežniki
- Besedila ob lebdenju prikažejo kodo, naslove, poudarke in znake HTML kot take, brez povratnih narekovajev, zvezdic ali `&lt;`; klik na besedo pod odprtim lebdečim oknom postavi kazalec, lebdeče okno pa izgine, ko razveljavitev spremeni njegovo besedilo.
- Sporočilo o napaki se prikaže, ko miškin kazalec obmiruje na težavi, ne šele ko skočite nanjo.
- Pomoč pri podpisu se odpre, ko dokončevanje pusti kazalec v klicu, sledi kazalcu, ko vdelan namig pred njim spremeni širino, prikaže svojo dokumentacijo kot oblikovano besedilo, dohaja tudi, ko tipkate hitreje, kot strežnik odgovarja, in deluje v Javi.
- Seznami dokončevanja se zaprejo, ko se kazalec premakne drugam, datoteka z dvema strežnikoma, na primer CSS z Emmetom, pa navede vnose drugega strežnika, ko jih prvi nima. Dokončevanja za Lua vstavijo oklepaje in nadomestna mesta, Lua pa prikazuje vdelane namige.
- Hitri popravki izpustijo refaktoriranja, ki jih strežnik onemogoči; popravki strežnika CSS se uveljavijo; preimenovanje z gopls in clangd doseže datoteke, ki jih noben urejevalnik nima odprtih, tudi drugič.
- »Hitro odpri« najde simbole z `#`, medtem ko teče strežnik urejevalnika, skoči na `file:line`, najde datoteke, ki jim Git sledi, čeprav jih zajema pravilo za prezrtje, in odpre izbrani simbol z označenim imenom; »Nazaj« po »Pojdi na definicijo« v na novo odprto datoteko naredi en korak.
- Vrstica stanja ponudi namestitev manjkajočega glavnega strežnika za HTML in CSS namesto drugega.

## Zagon, testiranje in odpravljanje napak
- Izhod testov iz go test in nextest se bere kot besedilo, »Izhod izvajanja testov« pa se odpre na začetku; test, ki ga uporabnik ustavi, ne šteje več kot neuspešen.
- »Poišči teste« z nextest navede teste; mapa brez orodja za testiranje ali z orodjem, ki ne zna našteti testov (Python brez pytest), pove zakaj, namesto da bi prikazala prazno podokno; po samem naštevanju podokno sporoči »Testi še niso bili zagnani«.
- »Odpravi napake v testu« zgradi testni program za Rust iz paketa, v katerem je test, in neuspešen test v Pythonu ustavi enkrat, ne še enkrat ob izhodu pytest.
- Razhroščevalnik se s trenutnimi orodnimi verigami ustavi ob panic v Rustu, prikaže izhod programov v Go, loči sporočila adapterja od izhoda programa in se odziva tudi pri 200.000 vrsticah izhoda.
- Dve spremenljivki z istim imenom sta vsaka v svoji vrstici; manjkajoči adapter za razhroščevanje navede jezik; spremenjeni `launch.json` se v meniju prikaže takoj, izbrana konfiguracija pa je vidna v svojem meniju.
- Ikona testa na robu ni več odrezana, klik nanjo pa zažene test, namesto da bi nastavil prekinitveno točko.

## Agenti
- Podokno agentov sporoči »Še ni sej« in ponudi začetek seje, dokler mapa nima nobene.
- Po previjanju nazaj se ena datoteka navede kot »Obnovljena 1 datoteka«, pogovor se pod »Nadaljuj« prikaže enkrat, napaka OpenCode se prikaže enkrat, previti zavihek Codex ali OpenCode pa se po ponovnem zagonu vrne s svojim agentom.
- Nadaljevana seja Claude ohrani čas vsakega vnosa; preimenovana seja Claude in arhiviran, a odprt zavihek AI se po ponovnih zagonih vrneta; neuspel zagon Claude pokaže svojo napako enkrat.
- Vnosno polje AI po preklopu zavihka prevzame trenutno izbiro urejevalnika, napaka OpenCode pa ne ponuja več prijave v Claude.
- V zavihku Claude /mcp odpre prekrivni prikaz MCP, sam /config pa odpre nastavitve; dolga imena v prekrivnih prikazih agentov se prelomijo, namesto da bi bila odrezana.

## Software Factory
- Trak postaj delovnega naloga je širok toliko kot njegove postaje, šteje »Sprejem« kot dosežen, ko je nalog sprejet, njegov »pred 9 min« pa šteje naprej, tudi ko noben delovni nalog ne teče.
- Obrazec »Nov delovni nalog« se prilega oknu, ne da bi ga razširil, s sivo pokaže, kaj še manjka, dokler nečesa ne vnesete, njegovo prazno polje »Kontrolni ukaz« pa obdrži, kar natipkate.
- Gumbi razvrstitve so omogočeni le tam, kjer nekaj naredijo, gumb za potrditev priprave pa je videti kot glavni šele, ko nekaj naredi.

## Datoteke, zavihki in okna
- Podokno Datoteke sporoči »Mape ni bilo mogoče najti«, ko je odprta mapa preimenovana ali izbrisana, in jo znova navede, ko se vrne; mapa brez pravice za branje to pove; dvoklik obdrži datoteko v lastnem zavihku.
- Kliki na vrstico zavihkov dosežejo zavihek pod miškinim kazalcem tudi po ponovnem zagonu z obnovljenimi delovnimi prostori ali po odprtju datoteke v delovni prostor v ozadju, zavihki pa obdržijo ikone; zavihek v ozadju prikaže neshranjene spremembe.
- Nov zavihek z »+« se odpre tam, kjer okno zdaj stoji; »Združi vsa okna« združi vsako okno z njegovo vsebino; ⌘W zapre nastavitve in okno registra ACP.
- Delovni prostori, obnovljeni ob zagonu, ohranijo vrstni red zavihkov in vrnejo zavihke s slikami, PDF-ji in risbami; vprašanje o zaupanju za delovni prostor v ozadju počaka, da ta pride v ospredje.
- Zamenjava v projektu doseže datoteke, katerih obnovljeni zavihek še ni bil prikazan, paleta ukazov pa se v trenutnem zavihku odpre pred stransko vrstico in inšpektorjem.

## Terminal in Git
- »⋯ skrite vrstice: 3« strnjenega bloka se razširi s klikom, vrstica ukaznega bloka pa ne prekriva več ukaza.
- Po zavrnjenem preklopu veje podokno Git prikaže trenutno vejo; razveljavitev sporočila commita, ki ga je napisala AI, odstrani tudi njegovo opombo.

## Nastavitve
- Cene in proračuni so prikazani z decimalno vejico, kjer jo uporablja vaša področna nastavitev; odprto okno z nastavitvami takoj prikaže spremembe, narejene na drugem Macu, v menijih ali v stranski vrstici.
- »Shranjena pravila za Claude« prikažejo stolpec »Velja za« v celoti.

## Aplikacija
- Ponovno odprtje aplikacije Dango takoj po izhodu jo zažene, namesto da bi prikazalo okno, ki takoj izgine; izhod ne poroča več o koncu povezave oddaljenega delovnega prostora, pogovorno okno za neshranjene spremembe pa poimenuje posamezno datoteko in ponudi »Shrani«.
- Ko mapi zaupate, vrstica stanja ne sporoča več, da predlogi delujejo le v zaupanja vrednih mapah.
- Pogovorno okno za oddaljeno povezavo pove, da Git, testi, vsebniki in razhroščevalnik tečejo na strežniku, ko to dovolite, podokno Vsebniki pa sproti posodablja starost vsebnika.
- Angleška besedila pišejo »…« brez presledka pred njim, kot macOS, v jezikih, ki se pišejo od desne proti levi, pa puščice drevesa datotek in iskanja kažejo v pravo smer.
- JSON se bere s serde_json 1.0.157, ki odpravlja dve objavljeni ranljivosti pri razčlenjevanju nezaupanja vrednega vnosa.
