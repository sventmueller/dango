## Távoli munkaterületek
- A Munkaterületek panel „+” menüjében a „Távoli számítógép…” SSH-n keresztül nyit meg egy munkaterületet egy másik gépen, a mappái mellett. A terminálok és az AI-ügynökök ott futnak; a sora mutatja a fiókot, a mappát és a kapcsolatot, a helyi menüje pedig az „Újracsatlakozás”, a „Leválasztás” és a „Kapcsolat szerkesztése…” parancsot kínálja. Újraindítás után ismét csatlakozik.
- A fájllista, a keresés, a „Gyors megnyitás” és az előnézet a fájlok egy csak olvasható másolatán dolgozik, amely követi a szervert. A mentés, a létrehozás, az átnevezés és a törlés a szerveren történik.
- A Git a szerveren fut: állapot, előkészítés, commit, elvetés, stash és push, a változásjelölőkkel a szerkesztőben.
- A nyelvi szerverek ezen a Macen, a másolaton futnak, anélkül hogy bármit elindítanának, amit a projekt beállít. A tesztek, a Prettier, a Docker, a továbbított portok, a CI és a visszaállítási pontok a szerveren futnak, amint kiválasztotta a „Futtatás a szerveren” lehetőséget.
- A hibakereső a szerveren indítja az adapterét Go, Node.js, Python és Rust esetén (a Rusthoz ott LLDB kell); a töréspontok a másolat fájljaiban állíthatók be, és ott is aktiválódnak.

## Munkaterületek
- A munkaterület pontja a Munkaterületek panelen azonnal követi az ügynökeit.
