## Editor
- Paleta de comenzi (⇧⌘P) listează fiecare comandă din bara de meniuri cu scurtătura și calea ei din meniu și o execută la fel ca meniul.
- „Extindeți selecția” (⌃⇧⌘→) și „Restrângeți selecția” (⌃⇧⌘←) extind selecția pas cu pas la codul din jurul ei și o restrâng din nou. Plierea, schița, calea de navigare și derularea fixată funcționează acum și fără server de limbaj pentru Rust, Go, TypeScript, JavaScript, Python și JSON.
- Cu mai multe cursoare, un accent tastat cu o tastă moartă sau ales din meniul unei taste ținute apăsate ajunge la fiecare cursor, iar un cursor adăugat deasupra sau dedesubt ajunge acolo unde l-ar duce tasta săgeată, inclusiv lângă emoji și pe rândurile încadrate.
- Fișierele de 20 MB sau mai mari și fișierele cu un rând mai lung de 10.000 de caractere, cum ar fi bundle-urile minificate, se deschid doar pentru citire, fără culori, pliere și server de limbaj, cu o notificare deasupra textului.
- Tastarea în fișiere foarte mari este mai rapidă: într-un fișier de 10 MB, fiecare tastă apare în aproximativ 11 ms.
- TypeScript și JavaScript afișează sugestii inline pentru numele și tipurile parametrilor.
- Etichetele de build Go setate ca `goBuildTags` în fișierul `.dango/settings.json` al proiectului ajung la gopls, astfel încât fișierele cu constrângeri de build primesc erorile și completările lor.

## Modificări din exterior
- Un checkout Git sau un agent care modifică multe fișiere deodată nu mai blochează aplicația.
- Fișierele deschise din dosare pe care lista de fișiere nu le-a extins niciodată urmează imediat o modificare de pe disc, nu doar când Dango trece în prim-plan.
- Un editor fără modificări nesalvate își păstrează cursorul, rândul din partea de sus a ecranului și istoricul de anulare atunci când un agent îi rescrie fișierul.
- O redenumire în mai multe fișiere se anulează în toate cu un singur ⌘Z, inclusiv în fișierele pe care nu le afișează niciun editor, atâta timp cât niciunul nu s-a modificat între timp.

## Bara de instrumente
- Butonul ramurii are o lățime fixă, astfel încât schimbarea ramurii nu mai face bara de instrumente să sacadeze; numele lungi de ramuri sunt scurtate.
