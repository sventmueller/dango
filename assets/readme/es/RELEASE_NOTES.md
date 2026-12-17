## Servidor
- El servidor conserva ahora las pestañas de agente y de terminal de los espacios de trabajo que ejecuta. Una pestaña abierta en el Mac o en el iPhone es la misma pestaña en todas partes, también para los espacios de trabajo en servidores remotos, y una pestaña en una carpeta en la que aún no confías aparece bloqueada hasta que confíes en ella.
- El Mac y el iPhone se mantienen con el servidor a través de cambios de red, reinicios y reconexiones: un prompt se envía una sola vez, no se pierde ninguna actualización y, cuando no queda claro si un mensaje ha llegado, la app te lo dice en lugar de volver a enviarlo.

## iPhone
- El iPhone lee las pestañas del servidor, así que un hilo abierto en el Mac aparece al instante.

## Por dentro
- La app llama al sistema a través de interfaces comprobadas en más lugares, y a CloudKit y Accesibilidad a través de vínculos revisados.

## Agentes
- Comprobado con Claude Code 2.1.352, Codex 0.179.0 y OpenCode 2.6.3.
