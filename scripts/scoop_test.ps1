# Disposable Windows runner only. Use the generated manifest and a loopback copy of the ZIP.
$ErrorActionPreference = 'Stop'
$env:SCOOP = Join-Path $env:RUNNER_TEMP 'scoop-test'
$env:HORUST_HOME = Join-Path $env:RUNNER_TEMP 'scoop-test-profile'
$core = Join-Path $env:SCOOP 'apps/scoop/current'
$shims = Join-Path $env:SCOOP 'shims'
$bucket = Join-Path $env:SCOOP 'buckets/horust/bucket'
New-Item -ItemType Directory -Force $bucket, $env:HORUST_HOME, $shims, (Split-Path $core) | Out-Null
Move-Item 'scoop-cli' $core
$cli = Join-Path $core 'bin/scoop.ps1'
$env:PATH = "$shims;$env:PATH"
$marker = Join-Path $env:HORUST_HOME 'settings.json'
Set-Content $marker 'preserve'
$manifest = Get-Content 'metadata/scoop/bucket/horust.json' -Raw | ConvertFrom-Json
$version = $manifest.version
$path = Join-Path $bucket 'horust.json'
$port = 45801
$server = Start-Process python -ArgumentList @('-m','http.server',"$port",'--bind','127.0.0.1','--directory','dist') -PassThru -NoNewWindow
try {
    $manifest.architecture.'64bit'.url = "http://127.0.0.1:$port/Horust-windows-x64-portable.zip"
    $manifest.version = '0.0.0'
    $manifest | ConvertTo-Json -Depth 10 | Set-Content $path -Encoding utf8
    for ($i = 0; $i -lt 30; $i++) {
        try { Invoke-WebRequest -Uri "http://127.0.0.1:$port/" | Out-Null; break }
        catch { Start-Sleep -Milliseconds 100 }
    }
    & $cli install --no-update-scoop horust/horust
    if ($LASTEXITCODE -ne 0) { throw 'Scoop install failed' }
    $manifest.version = $version
    $manifest | ConvertTo-Json -Depth 10 | Set-Content $path -Encoding utf8
    & $cli update horust
    if ($LASTEXITCODE -ne 0) { throw 'Scoop upgrade failed' }
    $current = Join-Path $env:SCOOP 'apps/horust/current'
    if ((Get-Content "$current/manifest.json" -Raw | ConvertFrom-Json).version -ne $version) {
        throw 'Scoop version mismatch'
    }
    if ((& "$shims/horust-mcp.exe" --version) -ne "horust-mcp $version") { throw 'MCP version mismatch' }
    if ((& "$shims/horust.exe" --version) -ne "horust $version") { throw 'GUI version mismatch' }
    & $cli uninstall horust
    if ($LASTEXITCODE -ne 0 -or (Test-Path "$current/horust.exe")) { throw 'Scoop uninstall failed' }
    if ((Get-Content $marker) -ne 'preserve') { throw 'Scoop changed profile data' }
} finally {
    Stop-Process -Id $server.Id -ErrorAction SilentlyContinue
}
