$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$build = (Resolve-Path (Join-Path $root 'rust/app/target/debug/codex-notices.exe')).Path
$queue = Join-Path $root 'data/codex-notices'
$binDir = Join-Path $queue 'bin'
New-Item -ItemType Directory -Force -Path $binDir | Out-Null
$binary = Join-Path $binDir 'codex-notices.exe'
Copy-Item -LiteralPath $build -Destination $binary -Force
$config = Join-Path $env:USERPROFILE '.codex/hooks.json'
if (-not (Test-Path -LiteralPath $config)) { throw 'No se encontró hooks.json; no se creó ni modificó ningún archivo.' }
$before = [System.IO.File]::ReadAllText($config)
$document = $before | ConvertFrom-Json -AsHashtable
if (-not $document.hooks) { throw 'Formato de hooks inesperado.' }
$command = "& '" + $binary.Replace("'", "''") + "' hook '" + $queue.Replace("'", "''") + "'"
foreach ($event in @('Stop', 'PermissionRequest')) {
    if (-not $document.hooks.Contains($event)) { $document.hooks[$event] = @() }
    foreach ($group in $document.hooks[$event]) {
        foreach ($hook in $group.hooks) {
            if ($hook.command -like '*codex-notices.exe*' -and $hook.command -like '* hook *') { $hook.command = $command }
        }
    }
    $already = @($document.hooks[$event] | ForEach-Object { $_.hooks } | Where-Object { $_.command -eq $command }).Count -gt 0
    if (-not $already) { $document.hooks[$event] = @($document.hooks[$event]) + @(@{ hooks = @(@{type='command'; command=$command; timeout=3}) }) }
}
$backup = Join-Path $root 'tmp/codex-hooks-before-notices.json'
if (-not (Test-Path -LiteralPath $backup)) { [System.IO.File]::WriteAllText($backup, $before, [System.Text.UTF8Encoding]::new($false)) }
if ([System.IO.File]::ReadAllText($config) -ne $before) { throw 'hooks.json cambió durante la preparación; no se aplicaron cambios.' }
$after = $document | ConvertTo-Json -Depth 50
[System.IO.File]::WriteAllText($config, $after, [System.Text.UTF8Encoding]::new($false))
Write-Output 'Se añadieron hooks de avisos conservando las entradas existentes. Codex debe revisar y confiar en las nuevas definiciones.'
