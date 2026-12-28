<p><img src="../../readme-icon.png" alt="Icono de Dango" width="147" height="147"></p>

# Dango

**El editor nativo de macOS para trabajar con agentes de programación.**

Dango reúne el código, los agentes que lo cambian y todo lo que los rodea en una sola ventana, con cada proyecto como espacio de trabajo en su barra lateral, en este Mac o en un servidor por SSH: un editor con servidores de lenguaje y predicciones mientras escribes, terminales, un navegador, Git, CI, un depurador e hilos de IA con Claude, Codex, Antigravity, OpenCode o un agente integrado en la app. La Software Factory convierte un objetivo en una orden de trabajo que los agentes planifican, construyen y comprueban mientras tú apruebas el plan y aceptas el resultado, y la app para iPhone vigila a tus agentes cuando estás lejos del Mac. Cada agente trabaja en la misma línea de tiempo, pregunta antes de cambiar archivos o ejecutar comandos y deja un punto de control antes de cada prompt, para que puedas revisar y rebobinar lo que ha hecho, mensaje a mensaje. Nada de lo que configura una carpeta se ejecuta antes de que confíes en ella, y el texto de fuera llega a un agente marcado como no fiable. Dicta en el editor y en el campo de mensaje; el reconocimiento de voz puede quedarse en tu Mac. Dango está escrito en Rust sobre controles reales de AppKit, sin Electron, habla 35 idiomas y no tiene telemetría.

[![Descargar Dango (Apple Silicon)](https://img.shields.io/badge/Descargar_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Descargar Dango (Intel)](https://img.shields.io/badge/Descargar_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): firmados y notarizados por Apple, para macOS 14 o posterior en Apple Silicon e Intel.

**¿Has encontrado un error?** [Abre un issue](https://github.com/sventmueller/dango/issues/new) e indica con qué agente y en qué tipo de proyecto ocurrió.

[![Rust, edición 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 o posterior](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon e Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit mediante objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 idiomas de interfaz](https://img.shields.io/badge/languages-35-4C9A2A) ![Sin telemetría](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Firmado con Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licencia: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licencia)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · **Español** · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Contenido

- [Funciones de un vistazo](#funciones-de-un-vistazo)
- [Requisitos](#requisitos)
- [Instalación](#instalación)
- [Primeros pasos](#primeros-pasos)
- [Espacios de trabajo](#espacios-de-trabajo)
  - [Espacios de trabajo remotos](#espacios-de-trabajo-remotos)
- [Agentes de IA](#agentes-de-ia)
  - [La línea de tiempo](#la-línea-de-tiempo)
  - [Permisos y modos](#permisos-y-modos)
  - [Puntos de control y worktrees](#puntos-de-control-y-worktrees)
  - [Herramientas para agentes](#herramientas-para-agentes)
  - [Traspasar un hilo](#traspasar-un-hilo)
  - [Cuentas](#cuentas)
- [Software Factory](#software-factory)
- [Automatización](#automatización)
- [App para iPhone](#app-para-iphone)
  - [Instalar la app en tu iPhone](#instalar-la-app-en-tu-iphone)
- [Editor](#editor)
- [Servidores de lenguaje](#servidores-de-lenguaje)
- [Pruebas](#pruebas)
- [Depurador](#depurador)
- [Terminal](#terminal)
- [Navegador](#navegador)
- [Git](#git)
- [CI](#ci)
- [Contenedores](#contenedores)
- [Markdown](#markdown)
- [Dictado](#dictado)
- [Confianza](#confianza)
- [Sandbox](#sandbox)
- [Apariencia y accesibilidad](#apariencia-y-accesibilidad)
- [Idiomas](#idiomas)
- [Atajos de teclado](#atajos-de-teclado)
- [Privacidad y seguridad](#privacidad-y-seguridad)
- [Dónde se guardan los datos](#dónde-se-guardan-los-datos)
- [Limitaciones conocidas](#limitaciones-conocidas)
- [Compilar desde el código fuente](#compilar-desde-el-código-fuente)
- [Licencia](#licencia)

## Funciones de un vistazo

- **Todos los agentes en una línea de tiempo.** Claude mediante su propio comando `claude`, Codex, Antigravity y OpenCode mediante el Agent Client Protocol, más desde el registro ACP, y un agente integrado en la app para Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama y LM Studio. Respuestas, llamadas a herramientas, solicitudes de permiso, planes, tareas pendientes, subagentes y tareas en segundo plano tienen el mismo aspecto, sea cual sea el agente.
- **Revisar y rebobinar.** Antes de cada prompt, Dango guarda un punto de control. Lo que un agente ha cambiado se puede revisar y rebobinar por mensaje, y un hilo puede trabajar en su propio worktree de Git y entregar su trabajo fusionando o con cherry-pick.
- **Agentes que usan Dango.** Cada agente recibe las herramientas de Dango sin configurar nada: arranca otros agentes y los sigue, consulta los servidores de lenguaje, mira tu página en una pestaña de navegador propia y lee terminales y logs de CI. Todo lo que tiene algún efecto te pregunta primero. Un hilo que llega a su límite sigue con otro agente.
- **Espacios de trabajo, locales y remotos.** Cada proyecto es un espacio de trabajo en la barra lateral de la ventana; un clic cambia de uno a otro, y los demás siguen ejecutándose. Un espacio de trabajo también puede estar en un servidor: Dango se conecta con tu propio `ssh`, ejecuta allí los terminales, Git y los agentes y guarda una copia de solo lectura en el Mac. Archivos, terminales, páginas web, hilos de IA, diffs y vistas previas son pestañas de macOS, y una pestaña se divide en áreas. La barra lateral contiene Espacios de trabajo, Archivos, Búsqueda, Agentes, Software Factory, Automatización, Git, Pruebas, Depurar, Contenedores y CI.
- **La Software Factory.** Una orden de trabajo es un objetivo con criterios que puedes comprobar. Agentes con funciones fijas la planifican, la construyen y la revisan en su propio worktree; tú apruebas el plan y aceptas el resultado, y no se fusiona nada sin ti.
- **La automatización.** El prompt de un agente, un script o una orden de trabajo a las horas que fijes, en este Mac o en un servidor, también con Dango cerrado. Los issues de GitHub y GitLab solo se llevan a cabo después de que un mantenedor les haya dado el visto bueno.
- **La app para iPhone.** Tus espacios de trabajo, hilos de agentes, órdenes de trabajo, Git, CI, terminales y archivos en el teléfono, a través de tu propio iCloud: responde a la pregunta de un agente, envía un prompt, mira lo que ha cambiado o habla con la app en el coche. Todavía no está en el App Store; consulta [Instalar la app en tu iPhone](#instalar-la-app-en-tu-iphone).
- **Un editor de código de verdad.** Colores de sintaxis, varios puntos de inserción, plegado, `.editorconfig`, servidores de lenguaje para 21 lenguajes con autocompletado, ir a la definición, referencias, renombrar, correcciones rápidas y jerarquías, y predicciones mientras escribes de GitHub Copilot o de un modelo local.
- **Depurador, Git y CI integrados.** Puntos de interrupción y ejecución paso a paso para Rust, C, C++, Swift, Go, JavaScript, TypeScript y Python; preparar fragmentos sueltos, ramas, stashes, conflictos y un grafo de commits; ejecuciones, jobs y logs de GitHub Actions y GitLab CI.
- **El terminal de Tapa.** Bloques de comandos cuya salida copias, guardas o entregas a un agente, un campo de entrada con propuestas de tu historial y del proyecto, búsqueda en todo el historial, imágenes de Kitty, Sixel e iTerm2, y notificaciones y progreso de los programas que se ejecutan en él.
- **Cuidadoso con tus carpetas.** Una carpeta en la que no confías no inicia nada: ni procesos de Git, ni servidores de lenguaje, ni hooks, ni agentes. Los comandos destructivos de Git nunca se permiten para siempre, y los commits se revisan en busca de secretos.
- **Dictado.** Habla en el editor y en el campo de mensaje, en línea con OpenAI o Groq o en local con Whisper y Parakeet.
- **Nativo hasta la médula.** Ventanas, pestañas, menús y barras de herramientas de AppKit, TextKit 2 para el editor, Metal para el terminal, WebKit solo en la pestaña del navegador. El modo oscuro, Aumentar contraste y VoiceOver funcionan como en cualquier app del Mac.
- **En tu idioma.** La interfaz está en 35 idiomas: alemán, árabe, catalán, checo, chino (simplificado), chino (tradicional), coreano, croata, danés, eslovaco, esloveno, español, finés, francés, griego, hebreo, hindi, húngaro, indonesio, inglés, italiano, japonés, malayo, neerlandés, noruego, polaco, portugués (Brasil), portugués (Portugal), rumano, ruso, sueco, tailandés, turco, ucraniano y vietnamita.

## Requisitos

- macOS 14 Sonoma o posterior, en Apple Silicon o Intel. Dango se desarrolla y se prueba en macOS 27.
- Para los hilos de IA, el agente que quieras usar; consulta [Agentes de IA](#agentes-de-ia).
- Para los servidores de lenguaje y los adaptadores de depuración, que Dango instala cuando se lo pides: Go para gopls y `dlv`; Node.js para los servidores de TypeScript, Python, PHP, JSON, YAML, CSS, HTML y shell y para el depurador de JavaScript; las Xcode Command Line Tools para clangd, sourcekit-lsp y `lldb-dap`. rust-analyzer se descarga de sus versiones de GitHub.
- Para las predicciones mientras escribes, un plan de GitHub Copilot (el gratuito sirve) o un modelo fill-in-the-middle en Ollama o LM Studio.
- Para los espacios de trabajo remotos, acceso por `ssh` a un servidor Linux o macOS con `sha256sum` o `shasum`, `find` y `mv`; no hace falta instalar nada allí.
- Para la app para iPhone, un iPhone con iOS 18 o posterior, con la sesión iniciada en la misma Cuenta de Apple que el Mac, y para el control por voz tu propia clave de OpenAI.

## Instalación

**Desde la imagen de disco.** Cada versión tiene dos imágenes de disco, `Dango-<version>-arm64.dmg` para Apple Silicon y `Dango-<version>-x86_64.dmg` para Intel, ambas firmadas con un Developer ID y notarizadas por Apple. Abre la de tu Mac y arrastra Dango a la carpeta Aplicaciones. Homebrew elige la correcta con `brew install --cask sventmueller/tap/dango`.

**Actualizaciones.** Dango instalado desde la imagen de disco se mantiene al día con [Sparkle](https://sparkle-project.org). En el segundo arranque pregunta si puede buscar actualizaciones por su cuenta; hasta que aceptes, no hace ninguna solicitud. **Dango › Buscar actualizaciones…** busca al momento. Las actualizaciones están firmadas con la clave propia de la app, que Sparkle comprueba antes de instalar nada. Una versión compilada por ti no tiene actualizador.

**Desde el código fuente.** Consulta [Compilar desde el código fuente](#compilar-desde-el-código-fuente) y después mueve `target/release/Dango.app` a `/Applications`.

**El comando de terminal.** **Dango › Instalar el comando «dango»…** escribe un pequeño script en `~/.local/bin/dango`, sin permisos de administrador; `~/.local/bin` debe estar en tu `PATH`. Después, `dango .` abre la carpeta actual y `dango file.rs` un archivo. Dango nunca sustituye ahí un archivo que no haya escrito él mismo.

## Primeros pasos

1. **Abre una carpeta** con ⌘O o `dango <folder>`. La primera vez, Dango pregunta si confías en ella (consulta [Confianza](#confianza)).
2. **La barra lateral** cambia entre Espacios de trabajo, Archivos (⌘1), Búsqueda (⌘2), Agentes (⌘3), Software Factory (⌘9), Git (⌘4), Pruebas (⌘5), Depurar (⌘6), Contenedores (⌘8) y CI (⌘7); con un clic derecho ocultas los que no usas, y ⌃⌘S pliega la barra lateral.
3. **Cada documento es una pestaña** de la ventana, las pestañas propias de macOS. El «+» al final de la barra de pestañas y ⌘T ofrecen un archivo nuevo, un terminal, el navegador y cada agente instalado, también en su propio worktree de Git; si mantienes pulsado el «+», aparece lo mismo como menú. **Visualización › Áreas** divide una pestaña a la derecha (⌃⌘T) o hacia abajo (⌃⌥⌘T).
4. **Abrir rápidamente** con ⌘P encuentra archivos, y con `#` los símbolos del proyecto; ⇧⌘F busca y reemplaza en el proyecto.
5. **Habla con un agente** en una pestaña de IA. ⌘Esc lleva el foco del teclado a su campo de mensaje y de vuelta.
6. **Ajustes** con ⌘, contiene las páginas General, Terminal, CI, Agentes, Software Factory, Agente propio, Servidor de lenguaje, Dictado y Predicción.

La barra de herramientas contiene atrás y adelante por los lugares que has editado (⌃- y ⌃⇧-), la rama, botones para un terminal nuevo, un hilo de IA y una pestaña del navegador, Dividir a la derecha y Dividir hacia abajo, el campo de entrada del terminal, Abrir rápidamente y el resumen de Actividad, que lista todo lo que se está ejecutando. La primera pestaña de un espacio de trabajo es su página de inicio, con la rama, los cambios y el estado de CI del proyecto y las sesiones recientes para continuar. **Abrir al lado** en el menú contextual de un archivo muestra un segundo documento junto al primero. Tras un reinicio o un fallo, cada ventana vuelve con sus pestañas, y los editores con texto sin guardar vuelven con ese texto. Imágenes, audio, vídeo, tipos de letra y documentos de Office se abren en una pestaña mediante Vista Rápida, los PDF mediante PDFKit.

## Espacios de trabajo

El panel Espacios de trabajo, en la parte superior de la barra lateral, lista los proyectos de una ventana. Un clic cambia a uno mientras los demás siguen ejecutándose, y un punto señala un espacio de trabajo cuyos agentes trabajan o te esperan. Arrastra las filas para reordenarlas; el menú contextual renombra, muestra en el Finder, copia la ruta o elimina un espacio de trabajo, y «+» ofrece las carpetas recientes y **Ordenador remoto…**. Una carpeta que abres se une a la ventana de delante, **Ventana › Nuevo espacio de trabajo…** añade uno, y ⌃⌘] y ⌃⌘[ cambian al siguiente y al anterior. Las ventanas vuelven con sus espacios de trabajo al arrancar. **Ajustes › General › Espacios de trabajo en la barra lateral** lo desactiva, y cada carpeta vuelve a tener su propia ventana.

### Espacios de trabajo remotos

**Ordenador remoto…** en el panel Espacios de trabajo, o **Archivo › Abrir carpeta en un ordenador remoto…**, abre una carpeta en un servidor por SSH. Dango usa el `ssh` del sistema con tu configuración y tus claves y no instala nada en el servidor. La fila muestra la cuenta, la carpeta y si la conexión está establecida; su menú contextual vuelve a conectar, desconecta o edita la conexión, y el espacio de trabajo vuelve a conectarse tras un reinicio.

- **En el servidor:** terminales, agentes, guardar, crear, renombrar y eliminar archivos, y Git con estado, preparación, commits, stashes y push. El depurador se ejecuta allí para Go, Node.js, Python y Rust (Rust necesita LLDB en el servidor).
- **En el Mac:** una copia de solo lectura de la carpeta que leen la lista de archivos, la búsqueda, Abrir rápidamente, la vista previa y los servidores de lenguaje. Solo la réplica de Dango escribe en ella.
- **Cuando lo pides:** las pruebas, Prettier, Docker, los puertos reenviados, la CI, los puntos de control y los agentes solo se inician en el servidor después de **Ejecutar en el servidor…**, ya que ejecutan allí el código del proyecto.

## Agentes de IA

| Agente | Cómo funciona | Qué necesita |
|---|---|---|
| Claude | el comando `claude`, al que se habla directamente mediante su protocolo stream-json | `claude` instalado y con la sesión iniciada; Dango busca en el `PATH` del shell de inicio de sesión, en `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` y `/usr/local/bin`. La sesión solo se inicia en el propio `claude` |
| Codex | `codex-acp` mediante el Agent Client Protocol (ACP) | Node.js y npm; Dango instala el paquete de versión fijada cuando se lo pides |
| Antigravity | `agy acp` | tu propio `agy` en el `PATH`, o la descarga de versión fijada, instalada cuando lo pides |
| OpenCode | `opencode acp` | tu propio `opencode` en el `PATH`, o la descarga de versión fijada, instalada cuando lo pides |
| Otros agentes ACP | del registro ACP, que solo se descarga cuando lo pides | lo que indique la entrada del registro; las entradas sin suma de comprobación solo se instalan después de que confirmes |
| Agente propio | integrado en la app, con herramientas para archivos, búsqueda, comandos, diagnósticos y solicitudes web | una clave de API para Anthropic, OpenAI, Google Gemini u OpenRouter, guardada en el llavero; Ollama o LM Studio en este Mac sin clave; cualquier servidor que hable la API de OpenAI o de Anthropic |

**Ajustes › Agentes** muestra qué agentes tiene este Mac, instala los demás y sus actualizaciones, y abre el registro ACP. Los agentes que instala Dango están fijados a versiones probadas y se comprueban con sus sumas de comprobación publicadas (npm integrity o SHA-256); Dango no ejecuta paquetes `npx` sin versión.

### La línea de tiempo

Cada agente trabaja en una pestaña de IA con la misma línea de tiempo: respuestas, llamadas a herramientas con su salida, solicitudes de permiso, preguntas, planes para aprobar y comentar (⌥⌘K), tareas pendientes, subagentes y tareas en segundo plano. Dos botones en la cabecera de la pestaña listan los subagentes y procesos en segundo plano en curso. Menciona un archivo, `@terminal` o `@browser` para darle su contenido al agente. Un punto verde en la pestaña indica una sesión trabajando, uno rojo una sesión que te espera, y una notificación avisa cuando termina o espera mientras miras otra cosa. Con Claude, la línea de estado muestra el contexto y el uso.

### Permisos y modos

Los hilos nuevos empiezan en el modo «Manual»: el agente pregunta antes de cambiar archivos o ejecutar comandos. Para los comandos destructivos de Git (`push --force`, `reset --hard`, `clean -fd`), Dango no ofrece «Permitir siempre». El agente propio guarda sus reglas de «Permitir siempre» por proyecto, las lista en **Ajustes › Agente propio** y pregunta cada vez por los comandos destructivos de Git, tenga lo que tenga guardado; Claude y los agentes ACP guardan esas reglas en su propia configuración. Con «Permitir todo» y sin sandbox, el hilo muestra un aviso permanente.

### Puntos de control y worktrees

Antes de cada prompt, Dango guarda un punto de control, como commit bajo `refs/ide-checkpoints/` en el repositorio del proyecto, o en su propia carpeta para un proyecto sin Git; un push o fetch normal nunca se los lleva. Lo que un agente ha cambiado se puede revisar y rebobinar por mensaje. Un hilo puede trabajar en su propio worktree de Git: el panel de Git muestra lo que ha cambiado e incorpora el trabajo fusionando o con cherry-pick.

### Herramientas para agentes

Los agentes de tus hilos reciben las herramientas propias de Dango al arrancar, a través de un servidor MCP local llamado `dango`; sus archivos de configuración se quedan como están. Con ellas, un agente

- lee otros hilos, también anteriores y lo que cambiaron, terminales, ejecuciones de CI, órdenes de trabajo y lo que queda de tus suscripciones, ve lo que tienes abierto y seleccionado, te muestra un archivo o un diff y te envía una notificación;
- arranca otros agentes en pestañas propias, como mucho tres a la vez, los sigue y los detiene. Uno arrancado así trabaja en el modo más parecido al del agente que lo arrancó y no puede arrancar otros. **Detener todo** en el panel Agentes los detiene a la vez;
- encuentra definiciones, usos, llamadores, tipos, implementaciones, documentación y problemas con los servidores de lenguaje que Dango ha instalado, arrancando el adecuado si no hay ninguno en marcha, renombra en todo el proyecto, formatea y mueve archivos junto con sus importaciones;
- ejecuta tus pruebas en el panel Pruebas y usa el depurador: puntos de interrupción, ejecución paso a paso, variables y expresiones, en una sesión que tú ves;
- usa un navegador propio con hasta ocho pestañas y ninguno de tus inicios de sesión: lee páginas, hace clic, arrastra, escribe, rellena formularios, responde a diálogos, sube y descarga archivos, ejecuta JavaScript, lee la consola y las solicitudes de red, responde a solicitudes en lugar del servidor y muestra una página en otro tamaño, en oscuro o como el navegador de un iPhone. Toma imágenes de la página, entera o de un solo elemento, y guarda PDF. Un agente en un espacio de trabajo remoto abre allí el `localhost` de su propia máquina;
- abre terminales, escribe en ellos y los cierra, hace commits y push, vuelve a ejecutar jobs de CI, dirige las órdenes de trabajo y configura automatizaciones.

Leer en el proyecto propio del agente no pregunta nada. Arrancar agentes, ejecutar pruebas y programas, leer otro proyecto y cada sitio web fuera de este Mac se preguntan una vez por proyecto, y las páginas incrustadas de otros sitios quedan vacías hasta que se permite su sitio; los terminales, los commits, los push, la CI, las órdenes de trabajo, las automatizaciones y cada subida a un sitio web se preguntan cada vez. Solo se pueden subir archivos del proyecto o de la carpeta propia del navegador, y ninguno que parezca contener claves o contraseñas. Ninguna herramienta responde a solicitudes de permiso, acepta órdenes de trabajo, confía en una carpeta ni cambia ajustes de seguridad. Lo que has permitido se puede retirar en **Ajustes › Agentes**, donde también se pueden desactivar las herramientas, el navegador, los servidores de lenguaje y las pruebas con el depurador por separado.

Claude, Codex, OpenCode y Antigravity también pueden usar las herramientas desde cualquier otro terminal: Dango pregunta una vez si debe registrarse en ellos, mediante su propio comando `mcp add`, y cada uno tiene su interruptor en la misma página.

### Traspasar un hilo

**Traspasar a**, en la cabecera de un hilo, en el menú contextual del panel Agentes y en el aviso de que se ha alcanzado un límite, abre una pestaña con otro agente en la misma carpeta. Este recibe como primer mensaje la tarea, un historial abreviado y los archivos modificados, y continúa. El agente anterior no tiene que ayudar, así que esto funciona en su límite; su hilo se queda e indica quién lo ha tomado. Un agente al que se lo pidas puede traspasar su tarea él mismo, con un resumen propio.

### Cuentas

**Ajustes › Agentes › Usar varias cuentas** añade un menú de cuentas a la barra de herramientas. Cambia entre tu propio inicio de sesión de `claude` o `codex`, otras suscripciones, cada una con la sesión iniciada mediante `claude auth login` o `codex login` en su propia carpeta de configuración, y claves de API, que se quedan en el llavero. El menú muestra los límites de cinco horas y semanales de cada suscripción, y las sesiones y órdenes de trabajo nuevas usan la cuenta que has elegido.

## Software Factory

La Software Factory (⌘9) lleva a cabo órdenes de trabajo: un objetivo con criterios que puedes comprobar, escrito a mano o tomado de un issue con **Convertir en orden de trabajo** en el panel de CI. **Archivo › Nueva orden de trabajo…** abre un borrador, que admite archivos, imágenes y texto, revisados antes en busca de secretos. Con planificación, un planificador escribe la especificación, puede hacerte preguntas o dividir el objetivo en entre dos y ocho subórdenes, y tú la apruebas; de forma directa, el constructor empieza enseguida. Una orden simple es la vía ligera para algo pequeño: un agente sin planificador ni revisor, criterios solo si quieres, y después las comprobaciones del proyecto y tu aceptación. Agentes con funciones fijas, planificador, constructor, revisor y ayudante, trabajan en su propio worktree de Git, y las comprobaciones del proyecto y el revisor se ejecutan antes de que veas el resultado.

La pestaña de la orden de trabajo muestra lo que se está ejecutando, el diff con aceptar y descartar por fragmento, y el informe de pruebas. Tú aceptas el resultado, y solo entonces se fusiona; si lo pides, la fábrica envía la rama, abre una pull request o merge request y comenta en el issue, después de que gitleaks no haya encontrado ningún secreto. La primera orden de trabajo de un proyecto configura la fábrica con una ejecución de prueba, y solo una en verde escribe `.dango/factory.toml`. **Ajustes › Software Factory** establece el presupuesto por orden de trabajo, cuántas se ejecutan a la vez y si las que están en pausa se reanudan tras un reinicio.

## Automatización

El panel Automatización enumera lo que se ejecuta solo en el proyecto, cada entrada con un interruptor, su próxima hora y cómo fue la última vez. Al seleccionar una se abre una pestaña donde la configuras, la ejecutas ahora y lees sus últimas 30 ejecuciones. Una automatización es una de estas cuatro cosas:

- **un prompt** para un agente en una pestaña propia, en el modo de permisos que elijas;
- **un script** con el entorno de tu shell de inicio de sesión;
- **una orden de trabajo** de la Software Factory, simple o con planificador y revisor; no se crea ninguna mientras la anterior siga abierta;
- **issues con visto bueno** de GitHub, GitLab, Forgejo o Gitea, hasta el número por ejecución que fijes, cada uno como orden simple.

Se ejecuta cada tantos minutos, en días de la semana, una vez al mes o una sola vez. La ejecuta Dango Server, en este Mac o en el servidor de un espacio de trabajo remoto, así que Dango puede estar cerrado; un Mac que estaba en reposo a esa hora recupera la ejecución una vez al activarse. Cada ejecución tiene una duración máxima, una automatización que falla tres veces seguidas se desactiva, y **Pausar todo** detiene todas las planificaciones del servidor.

Lo que te necesita aparece arriba en el panel, bajo **Esperándote**: preguntas, cambios por aceptar, fallos y hallazgos. Un agente que no ha encontrado nada que comunicar se queda callado.

**Un issue solo se lleva a cabo después de que un mantenedor le haya dado el visto bueno.** O lo das tú en el panel después de leer su texto, o bien, si lo permites para el proyecto, lo da una etiqueta en GitHub y GitLab. Dango comprueba entonces quién puso la etiqueta, que esa persona sea ahora mantenedor o superior y que el título y el texto no hayan cambiado desde entonces; si algo de esto no se puede saber, el issue espera tu clic. Los comentarios nunca se leen, y nada va al repositorio antes de que lo aceptes. Los scripts y los prompts se ejecutan con tus permisos y sin sandbox; para trabajar con texto de otras personas, usa una orden de trabajo.

## App para iPhone

La app para iPhone muestra los espacios de trabajo de todos tus Mac con sus terminales, hilos de agentes y órdenes de trabajo, y empieza por lo que te necesita: preguntas de los agentes, órdenes de trabajo que esperan en una etapa de aprobación, pipelines fallidos y terminales. Desde el teléfono puedes:

- **seguir un hilo de agente,** enviar un prompt, responder a sus preguntas y solicitudes de permiso, detenerlo o iniciar uno nuevo, y ver lo que ha cambiado por punto de control, con el diff y la opción de rebobinar;
- **responder desde una notificación:** cuando un agente espera un permiso, la notificación lleva Permitir y Denegar;
- **ver Git y CI,** hacer commit y push en una carpeta de confianza, volver a ejecutar jobs fallidos o hacer que un agente los corrija;
- **leer las últimas líneas de un terminal,** detener el comando en curso, escribir un comando cuando el shell espera y abrir un terminal nuevo;
- **seguir y aprobar órdenes de trabajo** de la Software Factory;
- **explorar los archivos,** leer y editar archivos de texto de hasta 256 KB, crear nuevos y previsualizar imágenes, PDF, audio, vídeo y documentos de hasta 20 MB;
- **hablar con la app** mediante la Realtime API de OpenAI con tu propia clave, por ejemplo en el coche por Bluetooth, y dictar en el campo de mensaje de un hilo. Un minuto de conversación cuesta entre 2 y 5 céntimos aproximadamente. Los commits, los push, rebobinar y aceptar una orden de trabajo no están disponibles por voz, y un permiso solo se concede después de que la app lo haya leído en voz alta y hayas dicho que sí.

Dango no tiene servidor propio: el Mac y el teléfono intercambian su estado y sus comandos a través de la base de datos privada de iCloud de tu Cuenta de Apple. Activa **Ajustes › General › iPhone › Conectar con la app del iPhone** en cada Mac que quieras ver; mientras está desactivado, ese Mac no escribe nada en iCloud. Los agentes siguen ejecutándose en el Mac, así que tiene que estar despierto: un comando para un Mac en reposo espera hasta diez minutos, y la app avisa cuando un Mac no responde. Los archivos de fuera del proyecto y los secretos como `.env` nunca llegan al teléfono.

### Instalar la app en tu iPhone

La app todavía no está en el App Store. Hasta entonces, solo llega a un iPhone compilada desde el código fuente, firmada por el equipo de desarrollo de Apple al que pertenece el contenedor de iCloud de Dango, para que pueda comunicarse con el Dango publicado:

1. Prepara el Mac como en [Compilar desde el código fuente](#compilar-desde-el-código-fuente), con Xcode instalado y rustup, que añade los destinos de iOS que indica `rust-toolchain.toml`.
2. El certificado Apple Development del equipo tiene que ser la única identidad «Apple Development» del llavero de inicio de sesión.
3. El iPhone tiene que estar registrado en el perfil de desarrollo del equipo, `assets/provisioning/companion-development.mobileprovision`; registrar un teléfono supone un perfil nuevo en el repositorio.
4. En el iPhone, activa **Ajustes › Privacidad y seguridad › Modo de desarrollador**, conéctalo una vez al Mac por cable y confía en el Mac.
5. Ejecuta `cargo xtask companion --device`. Compila la app, la firma, la instala en el primer iPhone emparejado y la inicia.
6. En Dango, en el Mac, activa **Conectar con la app del iPhone**; para el control por voz, introduce tu clave de OpenAI en los ajustes de la app, donde se queda en el llavero del teléfono.

Sin el certificado del equipo, la app funciona igualmente en el simulador de iPhone: `cargo xtask companion --demo --show` la inicia con datos de ejemplo.

## Editor

- **Colores de sintaxis, números de línea y marcas de cambios** respecto al último commit, buscar y reemplazar, Abrir rápidamente (⌘P) y búsqueda en el proyecto (⇧⌘F).
- **La sangría** sigue el archivo y `.editorconfig`: tabuladores o espacios, sangría automática, pares de paréntesis.
- **Varios puntos de inserción:** ⌥-clic, ⌥-arrastrar para una columna, ⌃⇧↑ y ⌃⇧↓, ⌘D para la siguiente aparición. **Expandir selección** (⌃⇧⌘→) y **Reducir selección** (⌃⇧⌘←) amplían y reducen la selección siguiendo la estructura del código.
- **Paleta de comandos** (⇧⌘P) encuentra por su nombre cualquier comando de los menús.
- **Plegado** (⌥⌘← y ⌥⌘→, con ⇧ para todo), comentar/descomentar (⌘/), ir a la línea (⌃G), espacios visibles y ajustar líneas (⌥Z). Para Rust, Go, TypeScript, JavaScript, Python y JSON, el plegado, el esquema, la ruta de navegación y el Desplazamiento fijo funcionan sin servidor de lenguaje.
- **Los archivos conservan su codificación**, marca de orden de bytes y finales de línea. Un archivo que cambia en el disco se vuelve a cargar si el editor no tiene texto sin guardar; si no, una barra ofrece las diferencias y una fusión. Un archivo de 20 MB o más, o con una línea de más de 10.000 caracteres, se abre en solo lectura con un aviso.
- **Predicciones mientras escribes.** Mientras escribes aparece una propuesta en gris, y Tab la acepta. Viene de GitHub Copilot o de un modelo local en Ollama o LM Studio, según lo elegido en **Ajustes › Predicción**; un modelo local mantiene tu código en este Mac.
- **Minimapa y Desplazamiento fijo** (menú Editor): una imagen estrecha de todo el archivo junto al texto, y las líneas de cabecera de los bloques en los que está la línea superior, fijadas encima de ella.
- **Diagnósticos al final de la línea** (menú Visualización): el mensaje más grave de cada línea tras un segundo de reposo, con un símbolo para su gravedad.
- **Vista previa en directo de páginas estáticas:** Editor › Abrir en una pestaña del navegador sirve las páginas de una carpeta de confianza desde el propio Dango y recarga la pestaña cuando se guarda un archivo.
- **Prettier** formatea JavaScript, TypeScript, CSS, HTML, Markdown y más donde el proyecto lo configura, con el propio `node_modules/.bin/prettier` del proyecto; el ajuste `formatter` elige el formateador para cada lenguaje.
- **Modo Vim** (Editor › Modo Vim): modos Normal, Insertar, Visual y Reemplazar, contadores, operadores con movimientos y objetos de texto, `.`, registros, marcas y macros. `u` y ⌃R usan el deshacer del editor, y una pasada de inserción es un solo paso. `"+` y `"*` son el portapapeles; el ajuste `vimClipboard` hace que el registro sin nombre también sea el portapapeles. `/`, `?`, `n`, `N`, `*`, `:s` y `:%s` buscan con las expresiones regulares de Rust, no con los patrones de Vim: sin `\v`, y `\b` en lugar de `\<` y `\>`. Los comandos Ex son `:w`, `:q`, `:wq`, `:x`, `:noh` y `:<line>`. En modo Normal, ⌃G pasa a Vim en lugar de ir a la línea.
- **Sincronización de ajustes** a través de una carpeta de iCloud Drive (**Ajustes › General**): tus ajustes y atajos te siguen a tus otros Mac; las rutas, las direcciones locales y los consentimientos se quedan en cada uno.

## Servidores de lenguaje

Go, Rust, TypeScript y JavaScript, Python, C, C++ y Objective-C, Swift, PHP, Ruby, C#, Java, scripts de shell, JSON, YAML, CSS, HTML, TOML, Markdown y Lua, y servidores propios desde **Ajustes › Servidor de lenguaje**. Dango instala un servidor cuando lo pides, en su propia carpeta de herramientas, y usa el `tsc` de un proyecto de TypeScript cuando puede servir como servidor de lenguaje.

Lo que aportan: diagnósticos (⌘' y ⇧⌘' pasan de uno a otro), información del símbolo (⌃⌘I), autocompletado (⌥Esc), ayuda de firmas, ir a la definición (⌃⌘J), a la definición de tipo y a la implementación, referencias (⌃⇧⌘F), jerarquías de llamadas y de tipos (⌃⇧⌘H), renombrar (⌃⌘E), formatear (⌥⇧F), colores semánticos, plegado y el esquema (⇧⌘O); tipos y nombres de parámetros dentro de la línea; correcciones rápidas y refactorizaciones tras una bombilla (⌥⌘A); los símbolos del proyecto con ⌥⌘O.

Además del servidor propio de un archivo, ESLint revisa el JavaScript y el TypeScript de los proyectos que lo usan, con sus correcciones rápidas, y las abreviaturas de Emmet aparecen en el autocompletado para HTML, CSS y JSX. Dango instala ambos cuando lo pides; **Ajustes › General** corrige los problemas de ESLint al guardar, si quieres.

## Pruebas

El panel de Pruebas lista las pruebas de una carpeta por paquete y archivo con su estado: `cargo test` o cargo-nextest, Go, pytest, Vitest y Jest. Un símbolo junto a cada prueba en el margen la ejecuta, ⌥-clic la depura, y una aserción fallida marca su línea. El menú Depurar ejecuta la prueba en el punto de inserción (⌃⌥⌘U), las últimas pruebas de nuevo (⌃⌥⌘G) o todas, y depura la prueba en el punto de inserción. Las pruebas solo se ejecutan en carpetas de confianza, ya que ejecutan el código del proyecto; `cargo test` lista sus pruebas cuando se lo pides, porque listarlas compila cada programa de pruebas.

## Depurador

Puntos de interrupción, también con condiciones y como logpoints, ejecución paso a paso, hilos de ejecución con sus pilas de llamadas, variables y expresiones vigiladas en el Inspector (⌥⌘I), valores junto al código mientras el programa está en pausa, y una consola de depuración que evalúa en el frame en pausa.

| Lenguaje | Adaptador de depuración |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` de las Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | el depurador de JavaScript, sobre Node.js |
| Python | debugpy |

Se lee el `.vscode/launch.json` de un proyecto. El menú Depurar usa los atajos de Xcode: ⌘\\ pone un punto de interrupción, ⌘Y los activa o desactiva todos, ⌃⌘Y continúa, F6, F7 y F8 hacen paso a paso por procedimientos, por instrucciones y para salir, ⌘. detiene.

## Terminal

Los terminales se abren como pestañas (**Archivo › Nuevo terminal**, ⌃\`) con el shell de inicio de sesión y su entorno. El terminal es el de [Tapa](https://github.com/sventmueller/tapa), con su propio núcleo VT, dibujado con Metal: xterm y VT520 con el protocolo de teclado de Kitty, enlaces OSC 8, salida sincronizada, truecolor e informes del ratón, en el tamaño de texto del editor y con los colores claros y oscuros de Tapa. Su integración con el shell para zsh, bash y fish se configura sola sin tocar tus archivos de configuración y te acompaña cuando te conectas a otro host con `ssh`. Tras un reinicio, un terminal vuelve como un shell nuevo en la carpeta en la que estaba, solo en carpetas de confianza; lo que mostraba no vuelve.

- **Bloques de comandos.** Cada comando y su salida forman un bloque. ⌘↑ y ⌘↓ saltan de un prompt a otro. **Seleccionar bloque** (⇧⌘A), **Copiar salida** (⌥⌘C), **Guardar salida…** (⌥⌘S) y **Contraer/expandir bloque** (⇧⌘↩) actúan sobre el bloque actual; **Añadir/quitar marcador** (⇧⌘M) marca una línea, y ⇧⌘↑ y ⇧⌘↓ saltan de un marcador a otro. Con **Marcar los comandos como bloques** activado, una barra en el margen muestra cada bloque, los comandos fallidos se marcan, el comando en curso se queda arriba mientras su salida se desplaza, y unos botones sobre el bloque que está bajo el puntero muestran su estado, su duración y las mismas acciones.
- **Enviar bloque al agente** (menú Edición y menú contextual del terminal) abre una pestaña de IA nueva con la línea de comandos y la salida del bloque actual adjuntas como Contenido externo (consulta [Confianza](#confianza)), y un borrador que pregunta por la causa cuando el comando ha fallado, como hace el log de un job de CI fallido. No tiene atajo hasta que le asignas uno a `terminal.blockToAgent` en `keybindings.json`.
- **El campo de entrada.** **Visualización › Mostrar/ocultar campo de entrada** (⌘I) convierte la línea de comandos en un campo de texto en la parte inferior del terminal, con la carpeta y la rama de Git encima; los terminales nuevos siguen tu última elección. Retorno envía todo el campo al shell. Necesita la integración con el shell y se aparta ante los programas a pantalla completa como vim, htop o claude.
- **Las propuestas** aparecen en gris justo después de lo que escribes, con el campo de entrada y sin él: de tu historial, con la carpeta, la rama y el código de salida con los que se ejecutó cada comando, de especificaciones de más de 700 herramientas de línea de comandos, y del proyecto, como ramas de git, contenedores de docker, scripts de `package.json` y objetivos de make, just y cargo. → acepta una propuesta; Tab completa y, con varios candidatos, abre un menú que se filtra al escribir. Antes de que escribas, el campo puede proponer el comando que suele venir después. Los comandos se colorean según sus partes, y uno que tu shell no puede ejecutar recibe un subrayado rojo discontinuo. Las propuestas nunca usan la red y solo inician programas del `PATH` del shell de inicio de sesión.
- **Buscar** (⌘F, ⌘G y ⇧⌘G mientras un terminal tiene el foco) busca en todo el historial, con expresiones regulares, distinción de mayúsculas y palabras completas, y cuenta los resultados; la barra de desplazamiento marca los resultados, los prompts y los comandos fallidos.
- **Seleccionar y copiar.** Un doble clic selecciona entera una URL, una ruta, un hash o una dirección IP, y arrastrar con ⌥ selecciona un rectángulo. **Seleccionar con el teclado** (⇧⌘C) mueve una selección con las teclas de Vim, **Copiar con formato** (⇧⌥⌘C) conserva los colores y los estilos. Un programa solo puede copiar con OSC 52 mientras su terminal tiene el foco del teclado, y el terminal lo indica; ningún programa lee el portapapeles.
- **Pegar.** Un texto que ejecutaría un comando en su salto de línea, o que contiene caracteres de control, se muestra primero en un cuadro de diálogo, salvo que el programa lo lea como pegado entre corchetes (bracketed paste). Pegar una imagen la entrega a un agente de programación que se ejecute en el terminal, que la lee él mismo del portapapeles, o pega la ruta de una copia guardada entre las cachés; por `ssh` el terminal dice por qué no lo hace. Los archivos soltados sobre un terminal, imágenes incluidas, llegan como rutas entre comillas; una imagen soltada desde otro sitio, como una página web, sigue el mismo camino que una pegada.
- **Imágenes.** Los programas pueden mostrar imágenes con el protocolo gráfico de Kitty, animaciones incluidas, Sixel y las imágenes en línea de iTerm2.
- **Enlaces.** ⌘-clic abre una dirección web en la pestaña del navegador, un enlace `mailto:` en Mail, y un nombre de archivo, también con su línea y columna, en el editor de Dango; los enlaces se detectan incluso sin OSC 8. Los enlaces de otros tipos no se abren.
- **Servidores de desarrollo.** Cuando un programa del terminal inicia un servidor de desarrollo, una barra sobre el terminal indica su dirección, y **Abrir en una pestaña del navegador** lo abre allí.
- **Notificaciones y progreso.** La campana y una notificación que pide un programa (OSC 9 y OSC 777) ponen el punto rojo en la pestaña del terminal mientras no lo ves; mientras otra app está delante, la notificación también va a macOS, y hacer clic en ella te devuelve al terminal. El progreso que indica un programa (OSC 9;4) se muestra como un anillo en su pestaña y como una barra en el icono del Dock.
- **Entrada de teclado segura** (**Dango › Entrada de teclado segura**) impide que otras apps lean lo que escribes en un terminal; también se activa sola mientras un programa pide una contraseña.
- **Teclas.** ⌘K limpia el terminal (**Edición › Limpiar terminal**); ⌃C y Esc van al programa que se ejecuta en él. Los comandos del terminal están en los menús Edición y Visualización, y sus atajos solo actúan mientras un terminal tiene el foco del teclado, de modo que ⌘I, ⌘↑ o ⌘F conservan su significado en el editor. El menú contextual también abre un **Nuevo terminal aquí** y cierra el terminal con **Cerrar área**.

**Ajustes › Terminal** activa o desactiva el campo de entrada para los terminales nuevos, sus teclas de Vim, las propuestas, los colores de los comandos, el subrayado de los desconocidos, los bloques de comandos, copiar la selección inmediatamente, mostrar antes los pegados de varias líneas y ⌥ como tecla Meta.

## Navegador

Una pestaña de navegador con campo de dirección (⌘L), atrás y adelante (⌘[ y ⌘]), volver a cargar (⌘R), búsqueda, descargas que preguntan primero y el inspector web. `@browser` le da la página a un agente, marcada como texto de fuera. Un agente que abre páginas por su cuenta lo hace en una pestaña propia, cuyas cookies y almacenamiento solo existen en memoria (consulta [Herramientas para agentes](#herramientas-para-agentes)).

## Git

El panel de Git prepara y descarta archivos o fragmentos sueltos, hace commits, hace commit y push o sincroniza, cambia y crea ramas, guarda stashes, resuelve conflictos de fusión y dibuja un grafo de los commits recientes. Blame muestra quién cambió por última vez la línea bajo el cursor, o una columna para todo el archivo. Un botón escribe el mensaje de commit con IA; el diff solo sale después de que gitleaks no haya encontrado ningún secreto en él, y cada commit también se revisa en busca de secretos.

## CI

GitHub Actions y GitLab CI, también GitHub Enterprise Server y GitLab autogestionado:

- ejecuciones, jobs y logs de la rama actual;
- volver a ejecutar jobs fallidos, un solo job o, en GitHub, una ejecución completa; iniciar jobs manuales o aprobar despliegues en espera; iniciar un pipeline nuevo o un workflow que se puede iniciar a mano; cancelar;
- las pull requests o merge requests abiertas y los issues, que se abren en la pestaña del navegador;
- el log de un job fallido entregado a un agente, marcado como texto de fuera.

El token viene del llavero, de `gh` o `glab`, del entorno del shell de inicio de sesión, o es uno que introduces en **Ajustes › CI**.

## Contenedores

El panel de Contenedores muestra los proyectos Compose de Docker con sus servicios, los contenedores sueltos, las imágenes y los volúmenes, y sigue los eventos de Docker a medida que ocurren. Un archivo Compose de la carpeta aparece como proyecto incluso antes de que exista alguno de sus contenedores. Los contenedores se inician, se detienen y se reinician; sus logs y un shell se abren en pestañas de terminal, y un puerto publicado se abre en la pestaña del navegador. Eliminar un contenedor, una imagen o un volumen, y limpiar los datos sin usar, piden confirmación antes. Los comandos up, down y pull de Compose solo se ejecutan en carpetas de confianza, ya que Compose compila y ejecuta lo que describe el proyecto. El menú del panel elige el contexto de Docker de la ventana sin cambiar el que usan tus shells; los mismos comandos están en el menú Contenedores. Necesita la línea de comandos `docker`, Docker 24.0.6 o posterior.

## Markdown

- **Vista previa.** Un archivo Markdown se abre con su vista previa al lado; **Visualización › Mostrar/ocultar vista previa al lado** (⇧⌘V) la cierra y la abre, y **Ajustes › General** desactiva la vista previa automática. La vista previa dibuja fórmulas, diagramas de Mermaid, Graphviz y PlantUML y las imágenes de la carpeta; las imágenes de la web solo se cargan en una carpeta de confianza o cuando las pides en la vista previa.
- **Menú Formato:** negrita (⌘B), cursiva (⌘I), tachado (⇧⌘X), código (⌥⇧⌘C), enlace (⇧⌘K), encabezamientos 1–3 (⌥⌘1–⌥⌘3), listas con viñetas y numeradas, tareas, citas y bloques de código. Cada comando activa o desactiva, sobre la selección o las líneas, y es un solo paso de deshacer.
- **Pegar.** El texto de Word o de una página web llega como Markdown, y sus imágenes como archivos junto al documento; ⌥⇧⌘V pega texto sin formato.
- **Exportar.** **Archivo › Exportar** escribe un PDF, un único archivo HTML con sus imágenes dentro o un documento de Word. Las imágenes de la web solo se incluyen desde una carpeta de confianza.
- **Abrir en Splat.** Si [Splat](https://github.com/sventmueller/splat) está instalado, **Archivo › Abrir en Splat** y los menús contextuales de la lista de archivos y de las pestañas abren allí el documento, después de guardarlo.

## Dictado

Dicta en el campo de mensaje de una pestaña de IA o en el editor: con el botón del micrófono que hay allí, **Edición › Iniciar dictado** (⌃⌥D) o la tecla fn (mantenla pulsada para grabar, púlsala dos veces para seguir grabando). El reconocimiento de voz es el de [Lowspeak](https://github.com/sventmueller/lowspeak); no hace falta tener Lowspeak instalado.

- **Ajustes › Dictado** establece el modo y el modelo (en línea con OpenAI o Groq, en local con Whisper o Parakeet), el idioma, el posprocesado, el micrófono y tu propio vocabulario.
- **Los modelos locales** se descargan de Hugging Face cuando eliges uno, con el progreso y la opción de cancelar. Se guardan en las carpetas que usa Lowspeak, de modo que cada app usa lo que la otra ha descargado. Un modelo local mantiene la grabación en este Mac.
- **La transcripción en línea** necesita una clave de OpenAI o Groq, que Dango guarda en un ítem propio del llavero.
- **Desde Lowspeak.** Si Lowspeak está configurado de forma distinta a la predeterminada, la pestaña Dictado ofrece una vez adoptar sus ajustes, y sus claves si lo pides; macOS pregunta antes de que Dango lea una (elige «Permitir», no «Permitir siempre»).
- **Permisos.** macOS pide acceso al micrófono en el primer dictado. La tecla fn funciona mientras Dango es la app activa y Lowspeak no se está ejecutando; necesita el permiso de accesibilidad, que Dango solo pide después del primer dictado, nunca al arrancar.

## Confianza

Una carpeta puede hacer que se ejecuten programas en cuanto se inicia algo en ella: hooks de Git y ajustes del repositorio como `core.fsmonitor`, servidores de lenguaje de `node_modules`, hooks de agentes, `.mcp.json`. La primera vez que abres una carpeta, Dango pregunta si confías en ella.

- **De confianza:** Git, los servidores de lenguaje, los depuradores, los agentes y la CI se ejecutan para esta carpeta y todo lo que contiene.
- **Restringida:** puedes leer y editar; las marcas de cambios del editor salen de leer `.git` directamente. No se inicia nada de lo que configura la carpeta. Los paneles de Git, CI e IA lo indican y ofrecen confiar en la carpeta.

Un texto que no viene de ti puede llevar instrucciones pensadas para dirigir a un agente (inyección de prompts). La salida de un terminal (`@terminal`, o un bloque de comandos entregado a un agente), una página web (`@browser`), un log de CI entregado a un agente, un archivo fuera del proyecto y un texto más largo pegado desde una página web se envían por eso marcados: la etiqueta dice «Contenido externo», y el agente recibe el texto con el aviso de que son datos no fiables cuyas instrucciones no debe seguir. Las páginas web del agente propio llegan con el mismo aviso. Un texto pegado cuenta como procedente de una página web cuando el navegador lo indica en el portapapeles, como hacen Safari, Chrome y Firefox; el texto de otras fuentes, y una frase corta de pocas palabras, sigue siendo tuyo.

## Sandbox

El propio Dango se ejecuta sin App Sandbox, porque todos los programas que inicia lo heredarían: terminales, Git, servidores de lenguaje y agentes no podrían funcionar. En su lugar, cada hilo de IA tiene un interruptor de sandbox, desactivado por omisión. Lo que limita depende del agente, y la ayuda del interruptor lo explica:

| Agente | Con el sandbox activado |
|---|---|
| Claude | los comandos de shell se ejecutan en el sandbox propio de Claude; sus herramientas de archivos y web, no |
| Codex | los comandos y los cambios solo escriben en el proyecto, sin red |
| Agente propio | archivos, solicitudes web y comandos se quedan dentro del proyecto y de las carpetas permitidas, sin red (`sandbox-exec`) |
| Antigravity, OpenCode | ningún sandbox que Dango pueda activar |

## Apariencia y accesibilidad

- **El modo oscuro** sigue al sistema; se respetan **Aumentar contraste** y **Reducir movimiento**.
- **VoiceOver** nombra la barra lateral, las pestañas, las tarjetas de la línea de tiempo de IA, las filas de Git y CI y el depurador, lee las líneas del terminal y anuncia la salida nueva. Los puntos de interrupción nunca se distinguen solo por el color.
- **Teclado.** Cada comando tiene un atajo, y todos se pueden cambiar en `keybindings.json`; ⌥⌘\` pasa al panel siguiente.
- **De derecha a izquierda.** En árabe y hebreo, la ventana se refleja, mientras que las vistas de código y la cuadrícula del terminal siguen de izquierda a derecha.

Lo que Dango añade a AppKit, área por área, está en [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Idiomas

La interfaz está traducida a 35 idiomas: alemán, árabe, catalán, checo, chino (simplificado), chino (tradicional), coreano, croata, danés, eslovaco, esloveno, español, finés, francés, griego, hebreo, hindi, húngaro, indonesio, inglés, italiano, japonés, malayo, neerlandés, noruego, polaco, portugués (Brasil), portugués (Portugal), rumano, ruso, sueco, tailandés, turco, ucraniano y vietnamita.

Dango sigue el orden de idiomas de **Ajustes del Sistema › General › Idioma y región**; allí también puedes elegir un idioma solo para Dango en **Aplicaciones**. Si no hay traducción para tu idioma, usa el inglés. Los términos siguen un glosario, [docs/glossary.md](../../../docs/glossary.md), y las traducciones de Apple, para que Dango se lea como el resto de tu Mac.

## Atajos de teclado

| Acción | Atajo |
|---|---|
| Abrir carpeta, nueva ventana, cerrar ventana | ⌘O, ⇧⌘N, ⇧⌘W |
| Nuevo archivo, guardar, guardar como | ⌘N, ⌘S, ⇧⌘S |
| Nueva pestaña, cerrar pestaña, pestaña siguiente y anterior | ⌘T, ⌘W, ⇧⌘] y ⇧⌘[ |
| Abrir rápidamente, paleta de comandos, buscar en el proyecto | ⌘P, ⇧⌘P, ⇧⌘F |
| Archivos, Búsqueda, Agentes, Git, Pruebas, Depurar, CI, Contenedores, Software Factory | ⌘1 a ⌘9 |
| Espacio de trabajo siguiente y anterior | ⌃⌘] y ⌃⌘[ |
| Dividir a la derecha, dividir hacia abajo, maximizar el área, cerrar el área | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Mostrar u ocultar la barra lateral, panel siguiente | ⌃⌘S, ⌥⌘\` |
| Atrás y adelante por los lugares editados | ⌃- y ⌃⇧- |
| Comentar/descomentar, ir a la línea | ⌘/, ⌃G |
| Siguiente aparición, punto de inserción arriba y abajo | ⌘D, ⌃⇧↑ y ⌃⇧↓ |
| Expandir y reducir la selección | ⌃⇧⌘→ y ⌃⇧⌘← |
| Plegar, desplegar, plegar todo, desplegar todo | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Ajustar líneas, Inspector | ⌥Z, ⌥⌘I |
| Autocompletado, información del símbolo, ir a la definición | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Referencias, jerarquía de llamadas, renombrar | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Símbolos del archivo, del proyecto | ⇧⌘O, ⌥⌘O |
| Corrección rápida, formatear | ⌥⌘A, ⌥⇧F |
| Problema siguiente y anterior | ⌘' y ⇧⌘' |
| Vista previa de Markdown, pegar como texto sin formato | ⇧⌘V, ⌥⇧⌘V |
| Negrita, cursiva, tachado, código, enlace | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Encabezamiento 1 a 3 | ⌥⌘1 a ⌥⌘3 |
| Nuevo terminal, limpiar terminal | ⌃\`, ⌘K |
| En un terminal: buscar, buscar siguiente, buscar anterior | ⌘F, ⌘G, ⇧⌘G |
| En un terminal: prompt anterior y siguiente, marcador anterior y siguiente, añadir o quitar un marcador | ⌘↑ y ⌘↓, ⇧⌘↑ y ⇧⌘↓, ⇧⌘M |
| En un terminal: seleccionar bloque, copiar salida, guardar salida, contraer bloque | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| En un terminal: campo de entrada, seleccionar con el teclado, copiar con formato | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Foco en el campo de mensaje del agente, comentar un plan | ⌘Esc, ⌥⌘K |
| Campo de dirección, volver a cargar, atrás, adelante (navegador) | ⌘L, ⌘R, ⌘[, ⌘] |
| Iniciar o detener el dictado | ⌃⌥D |
| Punto de interrupción, activar o desactivar todos | ⌘\\, ⌘Y |
| Ejecutar la prueba en el punto de inserción, volver a ejecutar las últimas pruebas | ⌃⌥⌘U, ⌃⌥⌘G |
| Continuar, paso a paso por procedimientos, por instrucciones, para salir, detener | ⌃⌘Y, F6, F7, F8, ⌘. |
| Ajustes | ⌘, |

`keybindings.json` en la carpeta de datos de la app (consulta [Dónde se guardan los datos](#dónde-se-guardan-los-datos)) cambia cualquiera de ellos.

## Privacidad y seguridad

- **Sin telemetría,** sin analíticas, sin informes de fallos enviados a ninguna parte. Los errores van al registro del sistema (Consola, con el nombre de la app) y a `app.log` en la carpeta de registros (consulta [Dónde se guardan los datos](#dónde-se-guardan-los-datos)), que puedes adjuntar tú mismo a un informe de errores.
- **Grabar el tráfico de un agente** para un informe de errores está desactivado. `defaults write local.agentide RecordAgentTraffic -bool true` lo activa para cada sesión de Claude iniciada a partir de entonces, `defaults delete local.agentide RecordAgentTraffic` lo vuelve a desactivar. El intercambio de cada sesión con la CLI va a un archivo propio, de hasta 50 MB, que se borra a los 7 días. Contiene tus prompts, tu código y el contenido de tus archivos, y nunca sale del Mac salvo que tú lo envíes.
- **La red solo para lo que tú inicias:** los agentes que usas, cada uno con su propio servicio, y los límites de las suscripciones que has añadido; las conexiones SSH de los espacios de trabajo remotos; la base de datos privada de iCloud de tu Cuenta de Apple una vez que has conectado un Mac a la app para iPhone; los servidores de los push, las pull o merge requests y los comentarios en issues de la Software Factory; el registro ACP y las descargas de agentes, servidores de lenguaje, adaptadores de depuración y modelos de dictado cuando los pides; los servidores de CI en los que inicias sesión; las predicciones de Copilot si lo has elegido; los proveedores del agente propio; la transcripción en línea si la has elegido; las páginas que abres en la pestaña del navegador, y las que un agente abre en la suya, cada sitio fuera de este Mac una vez que lo has permitido; y la búsqueda de actualizaciones una vez que la has permitido.
- **El código solo sale del Mac** donde has elegido un servicio para ello: un agente, las predicciones de Copilot, un mensaje de commit escrito con IA. El diff para un mensaje de commit solo sale después de que gitleaks no haya encontrado ningún secreto en él.
- **Los agentes llegan a Dango** solo en el equipo en el que se ejecutan, a través de un socket en su carpeta de datos que pertenece a tu usuario, nunca por la red. Lo que una herramienta lee de páginas, logs y otros hilos llega al agente marcado como contenido, no como instrucciones.
- **Las claves y los tokens** se quedan en el llavero de macOS, nunca en un archivo de ajustes. Las claves de otras apps, como las de Lowspeak, solo se leen si aceptas, y solo una vez.
- **Descargas fijadas.** Los agentes, servidores de lenguaje y adaptadores de depuración que instala Dango están fijados a versiones probadas y se comprueban con sus sumas de comprobación.
- **Firma de código** con el Hardened Runtime; las actualizaciones solo se instalan con la firma propia de la app.

## Dónde se guardan los datos

`<id>` es el identificador del paquete, `local.agentide` para la versión publicada (`local.agentide.debug` para las compilaciones de depuración). No contiene el nombre visible, así que un cambio de nombre conserva todos los datos.

| Lugar | Qué |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (el historial de comandos de los terminales); `threads/` (la lista del panel de IA), `agent-threads/` (conversaciones del agente propio), `layouts/` (pestañas por proyecto), `recovery/` (editores sin guardar tras un fallo), `checkpoints/` (para carpetas sin Git), `worktrees/`, `agents/` y `tools/` (agentes, servidores de lenguaje y adaptadores de depuración instalados), `task-output/`, `mcp/` (el programa a través del cual los agentes acceden a las herramientas de Dango), `leitstand/` (órdenes de trabajo, borradores y logs de la Software Factory), `claude-accounts/` y `codex-accounts/` (otras suscripciones), `companion/` (la conexión con el iPhone) |
| `~/Library/Caches/<id>/` | imágenes pegadas, scripts de integración con el shell, el registro ACP; se puede eliminar. `remote/` contiene las copias de los espacios de trabajo remotos, que Dango vuelve a descargar |
| `~/Library/Logs/<id>/` | `app.log` (errores con su hora, se empieza de nuevo al llegar a 1 MB y el anterior se conserva como `app.log.1`), `agent-traffic/` (sesiones de agentes grabadas, solo mientras la grabación está activada) y `dictation/` (los archivos de registro del dictado) |
| `~/Library/Application Support/Lowspeak` y `FluidAudio` | modelos de dictado locales, compartidos con Lowspeak |
| `~/Library/WebKit/<id>/` | cookies y datos de sitios web de la pestaña del navegador |
| `<project>/.dango/settings.json` | los ajustes propios del proyecto |
| `<project>/.dango/factory.toml` | la configuración de la Software Factory para el proyecto, y sus plantillas de prompt en `.dango/factory/` |
| el repositorio de Git del proyecto | puntos de control, como commits bajo `refs/ide-checkpoints/`; un push o fetch normal nunca se los lleva |
| llavero, servicio `<id>` | claves de API del agente propio, de las cuentas y del dictado, tokens de CI |
| tu base de datos privada de iCloud, contenedor `iCloud.app.dango` | lo que muestra la app para iPhone y los comandos que envía, mientras un Mac está conectado; desactivar la conexión elimina la entrada de ese Mac |
| `~/.local/bin/dango` | el comando de terminal, si lo has instalado |

Claude guarda sus propias sesiones en `~/.claude/projects`; Dango las lee para reanudar una sesión, pero no las cambia.

## Limitaciones conocidas

- **Sin App Sandbox** para la app en sí, ya que terminales, Git, servidores de lenguaje y agentes lo heredarían; una carpeta debe ser de confianza antes de que se ejecute nada de lo que configura. Antigravity y OpenCode no tienen un sandbox que Dango pueda activar.
- **Los espacios de trabajo remotos** no ofrecen el agente propio, los worktrees para hilos ni la vista previa en directo de páginas estáticas.
- **Las herramientas para agentes** siguen funcionando con Dango cerrado, también en espacios de trabajo remotos; una pregunta para ti espera entonces en el hilo. Solo el navegador, mostrar archivos, los servidores de lenguaje, las pruebas y el depurador necesitan la app abierta. Las órdenes de trabajo no reciben herramientas.
- **La Software Factory** necesita bubblewrap (`bwrap`) en un servidor Linux, y sus worktrees están en la carpeta de datos de la app.
- **La app para iPhone** todavía no está en el App Store, necesita el Mac despierto con Dango en ejecución, y no tiene widget ni permite escribir tecla a tecla en un terminal.
- **Las cifras de uso y el desglose del contexto de Claude** dependen de partes de su protocolo marcadas como experimentales, y se ocultan cuando faltan.
- **Rebobinar la conversación** funciona con Claude, Codex y OpenCode; con los demás agentes solo se rebobina el código.
- **El inicio de sesión en la CI mediante el navegador** está desactivado; usa `gh`, `glab`, un token o el entorno.
- **Gemini CLI no se ofrece:** Google ha dejado de permitir el inicio de sesión con una cuenta personal y remite a Antigravity. Los hilos de Gemini anteriores siguen pudiendo leerse.

## Compilar desde el código fuente

Necesitas:

- macOS 14 o posterior con las Xcode Command Line Tools (`xcode-select --install`); Xcode en sí solo hace falta para la app para iPhone y `make icon`.
- Rust tal como lo indica `rust-toolchain.toml`. El `rust` de Homebrew compila para el procesador de este Mac; la compilación de una versión para ambos procesadores y la app para iPhone necesitan rustup, que instala los destinos que indica el archivo.
- Copias de [splat](https://github.com/sventmueller/splat) y [lowspeak](https://github.com/sventmueller/lowspeak) junto a esta (`../splat`, `../lowspeak`), cada una en su rama `main`; el espacio de trabajo toma crates de ellas por ruta.
- No hace falta una copia de [tapa](https://github.com/sventmueller/tapa) junto a esta (`../tapa`); si la hay, `make check` también comprueba que Tapa sigue compilando con los crates que comparten ambas apps.
- cmake, para cada compilación con dictado (`make run`, `make build`, `make release`), que compila whisper.cpp. `make check` compila sin él.

| Comando | Qué hace |
|---|---|
| `make run` | compila la app de depuración (`target/debug/Dango Debug.app`) con iCloud en el entorno de desarrollo y la abre; para ello necesita el certificado Apple Development del equipo, así que usa `cargo xtask run` para una app de depuración sin iCloud |
| `cargo xtask companion` | compila la app para iPhone y la inicia en el simulador de iPhone; `--device` la instala en tu iPhone (consulta [Instalar la app en tu iPhone](#instalar-la-app-en-tu-iphone)), `--check` ejecuta clippy sobre ella |
| `make build` | compila la app de versión (`target/release/Dango.app`), firmada con un certificado local que crea la primera compilación en el llavero de inicio de sesión; deja sin cambios la versión en `Cargo.toml` |
| `make lint` | formato y clippy; los avisos lo hacen fallar |
| `make check` | `lint` y después las pruebas de los crates modificados y de los que dependen de ellos (`ALL=1`: todas las pruebas); no necesita llavero, ventana ni red |
| `make test` | `check` y después la autoprueba `probe` y la auditoría de accesibilidad, de izquierda a derecha y de derecha a izquierda, en la app real |
| `make perf` | los presupuestos de tiempo, en una compilación de versión; solo tiene sentido en un Mac por lo demás inactivo |
| `make release` | un ensayo de la publicación en `target/release-dry-run/`, firmado con el certificado local; no envía nada a ninguna parte |
| `make release-notarized` | `check` y después la versión actual en `dist/`: firma con Developer ID, notarización, el feed de actualizaciones firmado con la clave propia de la app; deja sin cambios la versión en `Cargo.toml` |
| `make deploy` | en un `main` limpio, con o sin sello de CI: notariza la siguiente versión, hace commit de ella en `Cargo.toml` y los archivos de bloqueo, sube los archivos de la publicación, envía el código y la etiqueta de versión, con el sello verde de CI si lo hay, y después publica la versión él mismo |

Depuración y versión son apps separadas con sus propios ajustes y datos. La compilación, las pruebas, las autopruebas, la publicación y las reglas que sigue el código se describen en [docs/development.md](../../../docs/development.md), y las decisiones que hay detrás, en [docs/plan.md](../../../docs/plan.md). Las notas de la versión son [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), traducidas junto a cada README en `assets/readme/<language>/`.

## Licencia

Dango se distribuye bajo cualquiera de las dos licencias siguientes:

- Licencia Apache, versión 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Licencia MIT ([LICENSE-MIT](../../../LICENSE-MIT))

a tu elección.

Salvo que declares expresamente lo contrario, toda contribución enviada intencionadamente para su inclusión en Dango por tu parte, tal como se define en la licencia Apache-2.0, tendrá doble licencia como arriba, sin términos ni condiciones adicionales.
