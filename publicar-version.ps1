# Publica una version nueva en GitHub Releases para que las apps la encuentren en Ajustes -> Acerca de.
# Uso (desde la raiz del proyecto, con los cambios ya subidos a GitHub con git push):
#   .\publicar-version.ps1 -version 1.0.1 -notas "Nuevo Ajustes y Catalogo"
#   .\publicar-version.ps1 -version 1.0.1 -notas "..." -pc      (agrega tambien el instalador de PC)
#   .\publicar-version.ps1 -version 1.0.1 -notas "..." -sinCompilar   (usa los APK ya hechos en el Escritorio)
# Requisitos (una sola vez): instalar GitHub CLI (https://cli.github.com) y ejecutar  gh auth login
param(
    [Parameter(Mandatory = $true)][string]$version,
    [string]$notas = "",
    [switch]$pc,
    [switch]$sinCompilar
)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
$repo = "jerson031/NextAnime-TV-1.0"

if ($version -notmatch '^\d+\.\d+\.\d+$') {
    Write-Host "La version debe tener 3 numeros, por ejemplo 1.0.1" -ForegroundColor Red
    exit 1
}
if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
    Write-Host "Falta GitHub CLI (gh). Instalalo desde https://cli.github.com y ejecuta: gh auth login" -ForegroundColor Red
    exit 1
}
$ErrorActionPreference = "Continue"
gh auth status 2>$null | Out-Null
$ghOk = ($LASTEXITCODE -eq 0)
$ErrorActionPreference = "Stop"
if (-not $ghOk) {
    Write-Host "gh no tiene sesion iniciada. Ejecuta: gh auth login" -ForegroundColor Red
    exit 1
}

# 1) Poner la version en tauri.conf.json y Cargo.toml (la app la lee de ahi)
$conf = "src-tauri\tauri.conf.json"
$cargo = "src-tauri\Cargo.toml"
$c = [IO.File]::ReadAllText((Resolve-Path $conf))
$c = [regex]::Replace($c, '"version":\s*"[^"]*"', '"version": "' + $version + '"', 1)
[IO.File]::WriteAllText((Resolve-Path $conf), $c)
$t = [IO.File]::ReadAllText((Resolve-Path $cargo))
$t = [regex]::Replace($t, '(?m)^version\s*=\s*"[^"]*"', 'version = "' + $version + '"', 1)
[IO.File]::WriteAllText((Resolve-Path $cargo), $t)
Write-Host "Version $version escrita en tauri.conf.json y Cargo.toml" -ForegroundColor Cyan

# 2) Compilar y firmar el APK (misma llave de siempre: crunchy-tv-debug.keystore)
$destino = Join-Path ([Environment]::GetFolderPath("Desktop")) "NextAnime-APKs"
$apk = Join-Path $destino "NextAnime-Universal-$version.apk"
if (-not $sinCompilar) {
    .\entregar.ps1 -version $version
}
if (-not (Test-Path $apk)) {
    Write-Host "No encuentro $apk. Revisa que la compilacion haya terminado bien." -ForegroundColor Red
    exit 1
}

# 3) Codigo de verificacion (SHA-256) que la app comprueba antes de instalar
$sha = (Get-FileHash $apk -Algorithm SHA256).Hash.ToLower()
$nombre = Split-Path $apk -Leaf
$cuerpo = "$notas`n`n$nombre sha256: $sha"
$archivos = @($apk)

# 4) Instalador de PC (opcional)
if ($pc) {
    .\entregar-pc.ps1 -instalador
    $pcDir = Join-Path ([Environment]::GetFolderPath("Desktop")) "NextAnime-PC"
    $inst = Get-ChildItem $pcDir -Include *setup*.exe, *.msi -Recurse | Sort-Object LastWriteTime -Descending | Select-Object -First 2
    foreach ($i in $inst) { $archivos += $i.FullName }
}

# 5) Crear el Release (el tag vX.Y.Z se crea en GitHub)
Write-Host "Publicando v$version en GitHub..." -ForegroundColor Cyan
gh release create "v$version" @archivos --repo $repo --title "NextAnime TV $version" --notes $cuerpo
if ($LASTEXITCODE -ne 0) {
    Write-Host "Fallo la publicacion. Si el tag ya existe, usa otra version." -ForegroundColor Red
    exit 1
}
Write-Host "Listo: https://github.com/$repo/releases/tag/v$version" -ForegroundColor Green
Write-Host "Recuerda subir con git los cambios de version (tauri.conf.json y Cargo.toml)." -ForegroundColor Yellow
