## Server Linux
- Un server Linux oferă acum iPhone-ului tot ce oferă un Mac, chiar și când Mac-ul dumneavoastră este oprit: starea Git, diff-uri, commit și push, răsfoirea, previzualizarea, crearea și salvarea fișierelor, rulări CI cu jurnalele lor, repornire și remediere, fiecare agent instalat pe gazdă în loc de trei agenți ficși, și Software Factory.
- iPhone vă anunță când un agent de pe un server Linux a terminat, un ordin de lucru vă așteaptă sau un pipeline a eșuat, și vă cere acolo permisiunile unui agent.
- Git, CI și Software Factory pe un server Linux folosesc datele de autentificare proprii ale gazdei (gh, glab sau variabile de mediu); nu se preia nimic de pe Mac-ul dumneavoastră.
- Software Factory pe un server Linux rulează controalele sale și comenzile agenților într-un sandbox bubblewrap. Fără un bubblewrap funcțional rămâne dezactivată, iar iPhone spune de ce.
- Începând cu Linux 6.12, sandboxul blochează și conexiunile către socketuri abstracte și semnalele către procese din afara lui și ține ascunse fișierele cu date de autentificare create abia după pornire.

## iPhone
- Spațiile de lucru ale unui server Linux nu mai apar de două ori cât timp Mac-ul dumneavoastră le are deschise.
