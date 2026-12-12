## Linux-szerver
- Egy Linux-szerver mostantól mindent kínál az iPhone-nak, amit egy Mac, akkor is, amikor a Maced ki van kapcsolva: Git-állapot, diffek, commit és push, fájlok böngészése, előnézete, létrehozása és mentése, CI-futások a naplóikkal, újraindítás és javítás, a hoszton telepített összes ügynök három rögzített helyett, valamint a Software Factory.
- Az iPhone szól, ha egy Linux-szerveren futó ügynök végzett, egy munkarendelés rád vár vagy egy pipeline sikertelen lett, és ott rákérdez egy ügynök engedélyeire.
- A Git, a CI és a Software Factory egy Linux-szerveren a hoszt saját hitelesítő adatait használja (gh, glab vagy környezeti változók); a Macedről semmit sem vesz át.
- A Software Factory egy Linux-szerveren az ellenőrzőpontjait és az ügynökök parancsait bubblewrap-homokozóban futtatja. Működő bubblewrap nélkül kikapcsolva marad, és az iPhone megmondja, miért.
- Linux 6.12-től a homokozó az absztrakt socketekhez való kapcsolódást és a rajta kívüli folyamatoknak küldött jeleket is letiltja, és rejtve tartja azokat a hitelesítőadat-fájlokat, amelyek csak az indítás után jönnek létre.

## iPhone
- Egy Linux-szerver munkaterületei már nem jelennek meg kétszer, amíg a Maceden meg vannak nyitva.
