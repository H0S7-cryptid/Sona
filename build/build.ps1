param([switch]$Installer)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:CARGO_TARGET_DIR = "$env:TEMP\sona-target"
$build = $env:CARGO_TARGET_DIR

if ((rustc -vV) -match 'host: x86_64-pc-windows-gnu') {
    $env:RUSTFLAGS = '-C link-arg=-static'
}

if ($Installer) {
    # Limit peak memory while compiling the embedded speech model.
    $env:CARGO_BUILD_JOBS = '1'
}

cargo build --locked --release --manifest-path "$root\Cargo.toml"
if ($LASTEXITCODE -ne 0) { throw 'Sona build failed' }
$exe = "$build\release\sona.exe"
if (-not $Installer) {
    $portable = Join-Path $root 'dist\portable'
    [void][IO.Directory]::CreateDirectory($portable)
    Copy-Item -LiteralPath $exe -Destination "$portable\Sona.exe"
    return
}

# All downloads happen on the build machine. Setup contains the complete payload.
$packages = Join-Path $build 'offline-setup'
[void][IO.Directory]::CreateDirectory($packages)
function Get-SonaPackage([string]$Url, [string]$Sha256) {
    $file = Join-Path $packages ([IO.Path]::GetFileName($Url))
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
        $ProgressPreference = 'SilentlyContinue'
        Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $file
    }
    if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $Sha256) {
        throw "Invalid package checksum: $file"
    }
    return $file
}

$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$crt = & $vswhere -products '*' -find 'VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT\msvcp140.dll' |
    ForEach-Object { Get-Item -LiteralPath $_ } |
    Sort-Object { $_.VersionInfo.FileVersionRaw } -Descending |
    Select-Object -First 1 -ExpandProperty DirectoryName
if (-not $crt) { throw 'Visual Studio x64 VC++ redistributable files are required to build Setup' }

$ort = 'onnxruntime-win-x64-1.23.2'
$archive = Get-SonaPackage "https://github.com/microsoft/onnxruntime/releases/download/v1.23.2/$ort.zip" `
    '0B38DF9AF21834E41E73D602D90DB5CB06DBD1CA618948B8F1D66D607AC9F3CD'
Expand-Archive -LiteralPath $archive -DestinationPath $packages -Force

$compiler = Get-SonaPackage 'https://github.com/jrsoftware/issrc/releases/download/is-6_7_4/innosetup-6.7.4.exe' `
    'A549929319F9120716677C685535CA4671E4B937B5FDC87E2585F32D8EB30E8C'
$inno = Join-Path $packages 'InnoSetup'
if (-not (Test-Path -LiteralPath "$inno\ISCC.exe")) {
    $options = @('/PORTABLE=1', '/CURRENTUSER', '/VERYSILENT', '/SUPPRESSMSGBOXES',
        '/NORESTART', '/NOICONS', ('/DIR="' + $inno + '"'))
    $process = Start-Process -FilePath $compiler -ArgumentList $options -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw 'Inno Setup extraction failed' }
}

$metadata = cargo metadata --format-version 1 --no-deps --locked --manifest-path "$root\Cargo.toml" | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Cannot read Sona version' }
$version = $metadata.packages[0].version
& "$inno\ISCC.exe" /Q "/DSonaVersion=$version" "/DSonaExe=$exe" "/DOrtDir=$packages\$ort" "/DCrtDir=$crt" "$PSScriptRoot\setup.iss"
if ($LASTEXITCODE -ne 0) { throw 'Sona installer build failed' }
