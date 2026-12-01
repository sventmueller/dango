## Terminal
- Promjena veličine prozora dok je terminal pomaknut unatrag u svojoj povijesti više ne ruši Dango.
- Program koji u memorijski pretinac pošalje više od 64 KB više tamo ne ostavlja odrezani dio; Dango zanemaruje cijeli zahtjev.
- Ispravljen je rijedak slučaj u kojem je terminal nakon pomicanja ili promjene veličine nakratko prikazivao stariji zaslon.

## AI kartica
- Prijava u Codex, ili u MCP poslužitelj putem Codexa, sada javlja je li uspjela, a otvoreni dijaloški okvir prikazuje novo stanje.

## Git
- Dango čita datoteku `.git` repozitorija točno kao Git, najviše 1 MiB i nikad kroz poveznicu, pa pripremljeni repozitorij više ne može natjerati Dango da čita gigabajte ili datoteku na koju poveznica pokazuje.
