# Run after building heim-control.exe from the clients Cargo workspace.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Helper,
    [string]$Out = (Join-Path $PSScriptRoot 'dist')
)
$ErrorActionPreference = 'Stop'
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
New-Item -ItemType Directory -Force -Path $Out | Out-Null
foreach ($name in 'heim.ico', 'heim-dark.ico') {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot "assets\$name") -Destination $Out -Force
}
$icon = Join-Path $Out 'heim.ico'
foreach ($app in 'Heim','HomeSetup') {
    $code = if ($app -eq 'Heim') { Join-Path $PSScriptRoot 'Heim.cs' } else { Join-Path $PSScriptRoot '..\..\deploy\HomeSetup.cs' }
    $target = Join-Path $Out "$app.exe"
    & $compiler /nologo /codepage:65001 /optimize+ /target:winexe /platform:x64 /r:System.Web.Extensions.dll /r:System.Drawing.dll /r:System.Windows.Forms.dll "/win32icon:$icon" "/out:$target" $code
    if ($LASTEXITCODE -ne 0) { throw "Failed to build $app" }
}
Copy-Item -LiteralPath $Helper -Destination (Join-Path $Out 'heim-control.exe') -Force
