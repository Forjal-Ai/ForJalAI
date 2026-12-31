# ForJalAI

> Forja tu IA en casa.

[English](README.md) · **Español**

ForJalAI es un programa para Windows que pone un modelo de IA en tu equipo y te deja hablar con él. Te hace dos preguntas, elige un modelo que vaya bien en tu máquina, lo instala y abre el chat. Sin cuenta, sin línea de comandos, y lo que escribes no sale de tu equipo.

![ForJalAI recomendando un modelo para este equipo](docs/images/start-es.png)

**[Descargar la última versión](../../releases/latest)** · Windows 10 u 11 de 64 bits · 8 MB, más el modelo que elijas

## Qué puedes hacer

- **Conversar** con un modelo que funciona en tu propio equipo. Las conversaciones se guardan en tu disco. Puedes adjuntar PDF, Word, Excel, PowerPoint, CSV y ZIP, textos y código, e imágenes si el modelo las ve.
- **Programar.** Abre una carpeta y pregunta por ella: el modelo lee los archivos, encuentra dónde pasa algo y propone cambios. No se escribe nada hasta que lo dices, y cada cambio se puede deshacer.
- **Darle herramientas.** Conecta aplicaciones (servidores MCP), cada una encerrada en un contenedor que solo ve las carpetas que le permitas. Añade habilidades: instrucciones que el modelo carga cuando una tarea las necesita.
- **Sacarle partido a tu equipo.** Mira a qué velocidad escribe cada modelo, deja que ForJalAI busque ajustes más rápidos y quédatelos solo si te gusta el resultado.

![Una conversación en ForJalAI](docs/images/chat-es.png)

## Qué modelos usa, y a qué velocidad

ForJalAI instala el motor que hace falta: [llama.cpp](https://github.com/ggml-org/llama.cpp) funciona en casi cualquier PC, con tarjetas de NVIDIA o de AMD, o sin ninguna. [Strata](https://github.com/Niko1221/Strata) y [Basalt](https://github.com/jesdga95/basalt) están para las tarjetas que pueden con ellos.

Estos son algunos de los modelos que ofrece. Los medimos con llama.cpp 1.2.0 en el mismo equipo, un Ryzen 5 5600X con 32 GB de memoria, con dos tarjetas distintas y sin ninguna, escribiendo un texto normal. En el tuyo será distinto, y ForJalAI te lo dice.

| Modelo | Descarga | Radeon RX 6650 XT, 8 GB | GeForce RTX 3060, 12 GB | Sin tarjeta | Encargos de programar resueltos |
|---|---|---|---|---|---|
| MiniCPM5 2B | 1,6 GB | 129 tokens/s | sin medir | 27 tokens/s | 0 de 5 |
| Gemma 4 E4B | 4,7 GB | 96 tokens/s | sin medir | 20 tokens/s | 5 de 10 |
| Ornith 1.5 9B | 5,8 GB | 52 tokens/s | 78 tokens/s | 8 tokens/s | 7 de 10 |
| gpt-oss 20B | 12,1 GB | 29 tokens/s (*) | 67 tokens/s (*) | 15 tokens/s | 10 de 12 |

(*) No cabe entero en la tarjeta: una parte la trabaja la memoria del equipo.

Un token es un trozo de palabra. Se lee a unos 5 por segundo.

Cuando un modelo reescribe un archivo con un cambio pequeño va más rápido, porque el motor adelanta lo que ya ha salido. En la RTX 3060, con un archivo de TypeScript, gpt-oss 20B pasa de 66 a 167 tokens por segundo, y Ornith 1.5 9B, de 115 a 230.

## Cómo se instala

1. Descarga `ForJalAI_…_x64-setup.exe` de la [última versión](../../releases/latest) y ábrelo.
2. Windows dirá que ha protegido tu equipo, porque ForJalAI no va firmado: un certificado cuesta dinero cada año. Pulsa **Más información** y luego **Ejecutar de todas formas**. Si antes quieres comprobar el archivo, cada versión publica su SHA-256, y esta orden te da el tuyo:

   ```powershell
   Get-FileHash .\ForJalAI_0.1.0_x64-setup.exe
   ```

3. Pulsa **Empezar**.

No pide permisos de administrador. Al desinstalarlo eliges si se van también tus conversaciones y tus modelos.

## A qué se conecta

Tus preguntas, las respuestas y tus archivos se quedan en tu equipo. No hay cuenta, ni estadísticas, ni anuncios. ForJalAI solo sale a Internet para esto:

| A dónde | Para qué |
|---|---|
| GitHub | Saber qué versiones hay de los motores y descargarlos, y avisarte de que hay un ForJalAI nuevo. Eso último se puede apagar en Ajustes |
| Hugging Face | Descargar los modelos que elijas |
| AMD | Bibliotecas que algunos motores necesitan con tarjetas Radeon |
| PyPI, npm y nodejs.org | Al preparar un motor que usa Python, conectar una aplicación o instalar los paquetes de un proyecto |
| Microsoft | Solo al instalar, si falta WebView2 |

Strata descarga sus modelos y sus motores con su propio instalador. Una aplicación que conectes solo sale a Internet si se lo permites.

## Qué puedes esperar

Es una versión temprana. Lo que se sabe que falta:

- Está probado en Windows 11. En Windows 10 debería funcionar, pero nadie lo ha probado todavía.
- Las pruebas de velocidad y «Afinar» solo sirven, por ahora, con llama.cpp.
- Al actualizar llama.cpp, tus modelos se pasan solos a la versión nueva, salvo el que no arranque con ella. Con Strata y Basalt hay que volver a configurar el modelo.
- Un modelo pequeño se equivoca con mucha seguridad. Comprueba lo que te importe.

Si algo falla, **Sistema › Diagnóstico** prepara un informe sin conversaciones. Lo lees antes de copiarlo, y nunca se envía solo. [Abre una incidencia](../../issues) y pégalo ahí.

## Compilarlo

Está en [CONTRIBUTING.es.md](CONTRIBUTING.es.md). El código y su documentación están en español.

## Apoyarlo

ForJalAI es gratis. Si te resulta útil, puedes [ayudar con una donación](https://www.paypal.com/paypalme/ForJalAI). [Contar lo que falla](../../issues) ayuda igual.

## Licencia

El código de ForJalAI se distribuye con la [licencia MIT](LICENSE). Copyright (c) 2026 WasFi99.

**El nombre «ForJalAI» y su logo no están cubiertos por esa licencia.** La licencia MIT se aplica al código, no a la marca: puedes usar, modificar y redistribuir el código, pero una versión modificada no puede llamarse «ForJalAI» ni usar su logo sin permiso.

Los componentes de terceros que lleva la aplicación tienen sus propias licencias; se pueden consultar en Ajustes → Acerca de → «Licencias de terceros». Los motores y los modelos se descargan aparte y también tienen las suyas.
