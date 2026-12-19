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
- Microsoft Edge WebView2 Runtime. Viene incluido en Windows 11 y en
  Windows 10 actualizado. Si la aplicacion no abre, pida a Informatica que
  lo instale. En equipos sin conexion a Internet hace falta el instalador
  "Standalone" de WebView2 Runtime, que se descarga de Microsoft en otro
  equipo con conexion. Si el instalador Evergreen funciona sin conexion
  depende de la politica del hospital y no esta comprobado.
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
RELEASE_MANIFEST.txt.sha256 lista el SHA-256 de los archivos del programa
(HospiAgenda.exe, WebView2Loader.dll y README.txt). No cubre RELEASE_MANIFEST.txt
ni portable-data: portable-data contiene sus datos y cambia con el uso. En Windows no existe shasum: abra PowerShell en esta
carpeta y ejecute (las rutas del archivo empiezan por ./):

  Get-Content .\RELEASE_MANIFEST.txt.sha256 | ForEach-Object {
    $hash, $ruta = $_ -split '\s+', 2
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $ruta.Trim()).Hash
    if ($actual -eq $hash.ToUpper()) { "OK       $ruta" } else { "DIFIERE  $ruta" }
  }

Cada linea debe decir OK. Si alguna dice DIFIERE, vuelva a copiar ese archivo
del programa desde el paquete original.

ACTUALIZAR UN USB YA EN USO
---------------------------
Copie encima solo los archivos del programa (HospiAgenda.exe,
WebView2Loader.dll, README.txt, RELEASE_MANIFEST.txt y su .sha256).
NUNCA sobrescriba ni sustituya la carpeta portable-data: contiene los datos
reales y se perderian los cambios hechos desde la ultima copia.
