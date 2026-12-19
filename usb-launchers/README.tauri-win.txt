HospiAgenda -- Instrucciones USB (Windows)
==========================================

Esta carpeta es una version portable de HospiAgenda para Windows 10 u 11 de
64 bits. No necesita instalacion.

COMO EJECUTARLA
---------------
1. Copie TODO el contenido de esta carpeta a la raiz del USB.
2. En el ordenador de destino, haga doble clic en HospiAgenda.exe.
3. Mantenga WebView2Loader.dll junto a HospiAgenda.exe: es necesario para
   abrir la aplicacion.

REQUISITOS
----------
- Microsoft Edge WebView2 Runtime. Viene instalado en Windows 11 y en
  Windows 10 actualizado. Si la aplicacion no abre, pida a Informatica que
  instale "WebView2 Runtime (Evergreen)" desde Microsoft.
- El ejecutable no esta firmado. Windows SmartScreen o el antivirus pueden
  mostrar un aviso la primera vez: elija "Mas informacion" y despues
  "Ejecutar de todos modos", o pida a Informatica que lo autorice.

DONDE SE GUARDAN LOS DATOS
--------------------------
Todos los datos se guardan en la carpeta portable-data, junto a
HospiAgenda.exe, en el propio USB:

  portable-data/
    data/
      contacts.json
      beepers.json
      settings.json
    backups/

Si la carpeta portable-data no existe, la aplicacion la crea al guardar el
primer cambio.

Para hacer una copia de seguridad, cierre la aplicacion y copie la carpeta
portable-data a un lugar seguro. Para restaurarla, cierre la aplicacion y
sustituya portable-data por esa copia.

VERIFICAR LA INTEGRIDAD
-----------------------
RELEASE_MANIFEST.txt.sha256 lista el SHA-256 de cada archivo. Se puede
comprobar en Windows con PowerShell, por ejemplo:

  Get-FileHash .\HospiAgenda.exe -Algorithm SHA256
