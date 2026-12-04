## Software Factory
- «Nueva orden de trabajo…» abre una pestaña de borrador en lugar de una pequeña hoja. Describes el objetivo en el mismo campo de redacción que en la pestaña de IA, con Markdown, y puedes arrastrar o pegar archivos, imágenes y texto; la app guarda copias con la orden de trabajo y revisa los adjuntos de texto en busca de secretos antes de empezar.
- Elige tú el proceso: con «Con planificación», un planificador escribe primero la especificación; «Directo» empieza a construir de inmediato.
- Con planificación, el planificador puede hacerte preguntas, que respondes en la pestaña, o dividir un objetivo grande en entre dos y ocho subórdenes. Puedes combinarlas, descartarlas o comentarlas antes de que se creen; una suborden que depende de otra espera hasta que esa se haya incorporado y luego empieza sobre el nuevo estado.
- La pestaña de la orden de trabajo muestra lo que está pasando ahora: el turno, el tiempo, el coste y las últimas llamadas a herramientas. Las preguntas del constructor muestran su texto con un campo de respuesta, y las solicitudes de permiso muestran el comando con «Permitir» y «Denegar».
- Revisas el diff en la propia pestaña: aceptas o descartas cada fragmento, marcas archivos como vistos y ves los hallazgos del revisor junto a su fragmento.
- El informe de verificación tiene dos niveles: primero los criterios, los controles superados y el coste; todo lo demás, en «Detalles».
- Un proyecto sin comandos de verificación confirmados empieza con una inicialización que los detecta, te deja elegir qué se copia también y hace una ejecución de prueba en un worktree propio; solo una ejecución de prueba en verde confirma la inicialización.
- Nombres más claros: «Informe de verificación», «Controles», «Rutas permitidas» y «Ayudante». La vista general vacía explica los cuatro pasos de una orden de trabajo.

## Pestaña de IA
- En las pestañas de Claude, un subagente o un comando de shell que tarda más de 10 segundos pasa a segundo plano, así que la conversación sigue mientras trabaja.
- El enlace al trabajo en segundo plano solo aparece en las pestañas de Claude, las únicas en las que hace algo.
- Un comando de Codex que la sandbox rechaza aparece ahora como una tarjeta de comando propia, también cuando Codex lo ejecutó desde un script.
- Con una suscripción de Claude, una conversación borrada ya no muestra costes en dólares.

## Espacios de trabajo
- La pestaña de bienvenida de un espacio de trabajo es la página de inicio del proyecto: su nombre, ruta, rama, archivos modificados y estado de CI, «Empezar» con nuevo hilo de IA, terminal, Apertura rápida y orden de trabajo, y «Continuar» con las últimas sesiones de agente de la carpeta.
- Al iniciar, la ventana aparece tras medio segundo, también con muchos espacios de trabajo: los que quedan fuera de la pantalla vuelven justo después.
- La selección en la lista de espacios de trabajo sigue gris cuando la lista tiene el foco del teclado.

## Editor
- Las sugerencias insertadas de rust-analyzer aparecen en cuanto ha cargado el proyecto, sin tener que desplazarse ni escribir antes.
