## Redigerare
- Mycket stora filer öppnas med mycket mindre minne: en fil på 100 MB tar nu omkring 300 MB i stället för mer än 540 MB.
- Filer med fler än omkring 600 000 rader visar alla sina rader; hittills förblev redigeraren tom längre ner och ett hopp till slutet visade ingenting.
- Att skriva i en lång fil med en språkserver hackar inte längre: redigeraren färglägger skärmen på nytt bara när serverns diagnostik faktiskt ändras, inte efter varje tangenttryckning.
- Varje tangenttryckning kostar mindre, även med mycket diagnostik vid radslut.
- I en Python-fil fungerar ihopfällning direkt efter öppnandet, efter indrag, tills filens struktur har lästs.

## Agenter
- Att stoppa en Claude-session som inte arbetar med något rapporterar inte längre något fel.
