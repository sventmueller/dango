## Účty Claude
- Nová nabídka „Účet Claude“ na panelu nástrojů přepíná mezi vaším vlastním přihlášením ke Claude, dalšími předplatnými Claude a klíči API z Claude Console. Nové relace a zakázky běží se zvoleným účtem, běžící si ponechávají ten svůj; předplatné a klíč API tak mohou pracovat vedle sebe a konverzace po dosažení limitu pokračuje pod jiným účtem.
- Další předplatné se přihlašuje v terminálu příkazem `claude auth login` a Dango přihlášení nikdy nevidí; s vaším vlastním účtem sdílí nastavení, dovednosti, pluginy, CLAUDE.md a historii. Klíče API zůstávají v klíčence tohoto Macu a odcházejí pouze ke Claude.
- Nabídka ukazuje pětihodinový a týdenní limit každého předplatného, zjištěné bez toho, aby se z nich cokoli spotřebovalo, a ikona na panelu nástrojů ukazuje pětihodinový limit aktivního účtu jako ukazatel.

## Pracovní prostory
- Přepínání pracovních prostorů v okně je mnohonásobně rychlejší: pracovní prostor drží své panely pohromadě, dokud není vidět, a vrací se okamžitě, místo aby se znovu sestavoval panel po panelu.
