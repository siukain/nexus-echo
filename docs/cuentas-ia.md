# Cuentas de IA en Nexus Echo

En la app de escritorio, abre **Configuración → Cuentas de IA**. También hay un acceso en **Inteligencia artificial**. Si la ventana es pequeña, pulsa el nombre de la sección actual para desplegar el menú.

## Cómo conectar cada servicio

| Servicio | Acción | Qué necesitas |
|---|---|---|
| ChatGPT · Codex | **Iniciar sesión con ChatGPT** y luego **Usar en reuniones** | Codex instalado y una cuenta con acceso a Codex |
| OpenRouter | **Conectar OpenRouter**, autorizar en el navegador y volver a la app | Una cuenta de OpenRouter con acceso al modelo elegido |
| OpenAI API | **Usar clave → Pegar clave → Validar y guardar** | Una clave de API que pueda consultar el catálogo de modelos |
| Ollama | Abrir Ollama y pulsar **Actualizar cuentas** | El servicio en ejecución y al menos un modelo instalado |

Con OpenRouter, OpenAI API u Ollama, pulsa **Elegir modelo** y selecciona un modelo de texto compatible con instrucciones y respuestas de chat. El catálogo puede incluir modelos de otros tipos. La selección se guarda para el análisis y la revisión. Reinicia Nexus Echo para aplicarla. Puedes comprobar el proveedor activo en **General → En uso ahora**.

El análisis, la voz, los avisos y la transcripción tienen configuraciones independientes. Conectar ChatGPT mediante Codex no habilita la voz ni la transcripción Realtime de OpenAI. La API tiene [facturación independiente](https://help.openai.com/en/articles/9039756-managing-billing-for-chatgpt-and-the-api-platform).

## Qué se guarda

- **ChatGPT** abre el [inicio de sesión de Codex](https://developers.openai.com/codex/auth/). La app usa un perfil de Codex separado y solicita almacenamiento de credenciales en el sistema. Si antes usabas una sesión de la terminal, vuelve a iniciar sesión dentro de Nexus Echo.
- **OpenRouter** abre el navegador e intercambia un código de un solo uso mediante [OAuth con PKCE](https://openrouter.ai/docs/use-cases/oauth-pkce). La página de autorización puede identificar el retorno local por su dirección localhost y un puerto temporal. Al autorizar, OpenRouter genera una clave para la app. El uso puede consumir créditos.
- **OpenAI API y OpenRouter** guardan una clave por proveedor y perfil en el llavero de macOS o el Administrador de credenciales de Windows. Si pegas una clave, el portapapeles puede conservarla. Pulsa **Verificar** para comprobar si el proveedor la acepta. La comprobación no garantiza saldo ni acceso a un modelo concreto.
- **Ollama** consulta el catálogo del servicio local. No solicita una clave.

## Si ya usabas una clave

Si la versión anterior guardó una clave en el archivo de credenciales del perfil, verás **Migrar clave** junto al proveedor. Nexus Echo guarda la clave en el sistema, la vuelve a leer y solo entonces retira esa entrada del archivo. Si encuentra otra clave diferente en el sistema, conserva ambas. El archivo de desarrollo del proyecto no se importa ni modifica.

## Desconectar o recuperar el acceso

Pulsa **Desconectar → Confirmar desconexión**. Se retira el acceso local para nuevas solicitudes. Las operaciones en curso pueden terminar. Si necesitas revocar la clave, hazlo también en el proveedor. Si caduca el acceso, vuelve a iniciar sesión en ChatGPT o reconecta OpenRouter. Para OpenAI API, usa **Cambiar clave**.

Si no aparece el navegador, comprueba que Codex esté instalado o que tengas un navegador predeterminado. Puedes cancelar desde Nexus Echo y volver a intentarlo. Si el sistema solicita desbloquear el llavero, confirma que el proceso corresponde a tu instalación de Nexus Echo antes de permitir el acceso.
