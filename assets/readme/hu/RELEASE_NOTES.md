## Terminál
- Ha egy ablak átméretezésekor egy terminál vissza van görgetve az előzményeiben, a Dango már nem omlik össze.
- Ha egy program 64 KB-nál többet küld a vágólapra, már nem marad ott levágott rész; a Dango a teljes kérést figyelmen kívül hagyja.
- Javítva egy ritka eset, amikor egy terminál görgetés vagy átméretezés után rövid ideig egy régebbi képernyőt mutatott.

## AI-lap
- A Codexbe, vagy a Codexen keresztül egy MCP-kiszolgálóra való bejelentkezés most jelzi, hogy sikerült-e, és egy nyitott párbeszédablak az új állapotot mutatja.

## Git
- A Dango pontosan úgy olvassa egy tároló `.git` fájlját, mint a Git, legfeljebb 1 MiB-ot belőle, és soha nem hivatkozáson keresztül, így egy előkészített tároló már nem veheti rá a Dangót, hogy gigabájtokat vagy a hivatkozás célfájlját olvassa.
