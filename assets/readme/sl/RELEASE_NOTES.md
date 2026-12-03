## Oddaljeni delovni prostori
- »Oddaljeni računalnik …« pod »+« v podoknu Delovni prostori odpre delovni prostor na drugem računalniku prek SSH, ob vaših mapah. Terminali in agenti AI tečejo tam; njegova vrstica prikazuje račun, mapo in povezavo, njegov kontekstni meni pa ponuja »Znova poveži«, »Odklopi« in »Uredi povezavo…«. Po ponovnem zagonu se znova poveže.
- Seznam datotek, iskanje, »Hitro odpri« in predogled delajo na kopiji datotek samo za branje, ki sledi strežniku. Shranjevanje, ustvarjanje, preimenovanje in brisanje potekajo na strežniku.
- Git teče na strežniku: stanje, priprava za commit, commit, zavrženje, stash in push, z oznakami sprememb v urejevalniku.
- Jezikovni strežniki tečejo na tem Macu na kopiji, ne da bi zagnali karkoli, kar nastavi projekt. Testi, Prettier, Docker, posredovana vrata, CI in kontrolne točke tečejo na strežniku, ko izberete »Zaženi na strežniku«.
- Razhroščevalnik zažene svoj adapter na strežniku za Go, Node.js, Python in Rust (Rust tam potrebuje LLDB); prekinitvene točke se nastavijo in sprožijo v datotekah kopije.

## Delovni prostori
- Pika delovnega prostora v podoknu Delovni prostori takoj sledi njegovim agentom.
