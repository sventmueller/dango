## Editor
- El text que escrius mentre es desa un fitxer ja no es pot perdre després d’un error greu: la còpia de recuperació només s’elimina quan el document s’ha desat de debò, i una tasca de còpia antiga no pot ni esborrar una còpia més nova ni recuperar-ne una d’eliminada.
- Desar sempre acaba: quan el disc està ocupat o no està disponible, Dango ho torna a provar durant un temps limitat sense quedar-se encallat, després et diu per què i manté els canvis no desats a l’editor en lloc de penjar-se o indicar que tot ha anat bé.
- Obrir i desar fitxers té prioritat sobre les previsualitzacions i el manteniment en segon pla, de manera que una previsualització de Markdown lenta o una carpeta molt ocupada ja no retarden ⌘S; la configuració i la disposició de les finestres ja no s’escriuen al fil principal quan el disc està ocupat.
- Ves a la definició, Cerca els usos i la llista de símbols preparen els resultats fora del fil principal, consulten cada línia directament en lloc de tornar a llegir el fitxer i ignoren les respostes que arriben després que hagis escrit o canviat de pestanya.
- En acceptar un suggeriment de la predicció només se substitueix la part modificada del document, i la comprovació de secrets abans d’enviar text a un proveïdor extern s’aplica ara exactament al text que s’envia, fins i tot quan un fitxer es torna a obrir amb un altre contingut.

## Agents
- Adjuntar fitxers a un missatge ja no els llegeix al fil principal; els fitxers grans i els fragments de línies només es llegeixen fins on cal, i els adjunts mantenen l’ordre, independentment del temps que trigui cadascun.
- Les claus d’API es llegeixen del clauer en el moment d’usar-les en lloc de quedar-se a la memòria tota la sessió, després s’esborren de la memòria i no apareixen a la sortida de diagnòstic.
- Dango controla quanta memòria ocupen els seus terminals, editors, historials d’agents i imatges i, quan falta memòria, allibera dades de les pestanyes que fa una estona que no es veuen, sense tocar l’historial, el desplaçament enrere, les seleccions ni el text no desat.

## Seguretat
- La confiança en un projecte ara segueix la carpeta a la qual apunta un enllaç: un enllaç que es mou a una altra carpeta es torna a comprovar, i un fitxer de confiança il·legible bloqueja els canvis en lloc de ser sobreescrit.

## Dango Server
- Les sol·licituds als agents sempre reben resposta: un inici fallit, un error greu durant una sol·licitud o una connexió perduda acaben les sol·licituds en espera amb un motiu clar, un procés nou pren el relleu i cap ordre s’executa dues vegades; la cua té una mida limitada i sempre deixa lloc per aturar una sessió.

## iPhone
- Un fil compta com a actiu mentre els seus agents en segon pla s’executen, també després que hagi acabat la seva pròpia resposta.
- Les execucions i els jobs de CI omesos, cancel·lats o acabats sense resultat es mostren com a tals en gris en lloc de com a correctes, i un job omès diu que no té log en lloc d’afirmar que el repositori no existeix.
- Els esborranys de la Software Factory es poden mostrar, editar, iniciar i descartar a l’iPhone; una pestanya d’esborrany oberta recull els canvis fets a l’iPhone, i l’iPhone es connecta a un servidor reiniciat en lloc de l’antic.
