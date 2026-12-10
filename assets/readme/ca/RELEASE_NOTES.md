## Configuració
- La finestra de configuració s’organitza com la del mateix macOS: les pàgines en una barra lateral amb els seus símbols, el nom de la pàgina com a títol de la finestra i cada pàgina en seccions de caixes arrodonides, amb el títol d’una fila a l’esquerra, el seu interruptor o control a la dreta i la seva explicació en gris a sota. La pàgina “General” s’agrupa en finestres, mides de la lletra, editor, navegador i sincronització.

## Espais de treball i Git
- Git té un símbol propi a la barra d’activitat, dues branques que es fusionen, amb el nombre de canvis a la cantonada.
- La llista d’espais de treball és més tranquil·la: cada fila mostra el nom sobre la carpeta que has triat i el que t’espera, sense símbol de carpeta.

## Agents
- Els permisos de Codex es queden amb tu: si no se li diu el contrari, Codex 0.175 passa els permisos d’algunes sessions d’OpenAI al seu propi agent revisor, així que ara Dango sempre demana que t’arribin a tu.
- Un fil de Claude torna a poder continuar amb un altre compte amb Claude Code 2.1.341, que si no es nega a reprendre una sessió iniciada per un altre compte.
- El menú de comptes torna a mostrar la primera capçalera, i els comptes ja no porten l’espurna de l’agent; les capçaleres els agrupen.

## Corregit
- Canviar d’espai de treball podia deixar la finestra sense dibuixar-se i rebutjant qualsevol avís, inclosa la confirmació per sortir, quan AppKit generava un error en reagrupar les pestanyes. Ara el canvi sempre s’acaba i la finestra recupera les pestanyes.
- Totes les dependències s’han actualitzat a la versió més recent.
