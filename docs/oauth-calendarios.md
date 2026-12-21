# Activar el acceso web a calendarios en Nexus Echo

La persona que publica Nexus Echo registra la aplicación una vez por proveedor. Cada cliente elige su cuenta y autoriza la lectura desde el navegador. Si falta un registro, la app mantiene disponibles Calendario del Mac y los archivos ICS.

## Google Calendar

1. En Google Cloud, crea o selecciona el proyecto de Nexus Echo y habilita Google Calendar API.
2. Configura la marca, la audiencia y el consentimiento. Durante las pruebas, incluye las cuentas de prueba autorizadas. Antes de distribuir la aplicación, revisa los requisitos de verificación de los permisos solicitados.
3. Crea un cliente OAuth de **aplicación de escritorio**. El asistente usa PKCE y recibe el retorno en `http://127.0.0.1:<puerto>/` con un puerto libre por intento.
4. Configura `NEXUS_GOOGLE_CLIENT_ID` en el entorno de compilación. Si el registro de escritorio requiere el valor `client_secret` para canjear el código, usa `NEXUS_GOOGLE_DESKTOP_PUBLIC_SECRET` únicamente para ese cliente instalado. Todo valor incluido en el paquete es legible. Nunca incluyas secretos de un cliente web.

Nexus Echo solicita `openid`, `email` y `https://www.googleapis.com/auth/calendar.events.readonly`. Consulta el [flujo de Google para aplicaciones instaladas](https://developers.google.com/identity/protocols/oauth2/native-app).

## Outlook y Microsoft 365

1. En Microsoft Entra, registra Nexus Echo para cuentas de organizaciones y cuentas personales de Microsoft. La aplicación usa la autoridad `common`.
2. En Autenticación, agrega la plataforma **Aplicaciones móviles y de escritorio** con la URI `http://localhost`. El asistente elige el puerto local al iniciar la sesión. Consulta las [reglas de redirección de Microsoft](https://learn.microsoft.com/en-us/entra/identity-platform/reply-url).
3. Usa permisos delegados de Microsoft Graph para `User.Read` y [Calendars.ReadBasic](https://learn.microsoft.com/en-us/graph/api/calendar-list-calendarview?view=graph-rest-1.0). La aplicación también solicita `offline_access` para renovar la sesión. Algunas organizaciones requieren autorización administrativa.
4. Configura `NEXUS_MICROSOFT_CLIENT_ID` con el identificador de aplicación. El flujo usa un cliente público con PKCE, sin secreto de aplicación.

## Compilar y verificar

Exporta las variables de los proveedores habilitados en el entorno que ejecuta `npm run package:mac`. Se puede activar uno solo. Comprueba los indicadores `calendarWeb` de `artifacts/release/Nexus Echo.app/Contents/Resources/bundle.json`. Cambiar el registro requiere volver a compilar y firmar el paquete.

El empaquetado prueba el retorno local, los proveedores y el almacenamiento con datos simulados. Para validar una publicación con cuentas autorizadas, comprueba el consentimiento, la primera sincronización, la reapertura de la app, la renovación y la desconexión. Repite la prueba por proveedor y verifica también la cancelación en el navegador.

## Datos y desconexión

La aplicación guarda las credenciales por perfil en el llavero del Mac. Consulta hasta 25 eventos del calendario principal por cuenta durante los próximos siete días. La desconexión elimina la sesión local y retira esos eventos de la vista. Para revocar el consentimiento, quita también el acceso desde la cuenta del proveedor. Las pautas ya creadas se conservan.
