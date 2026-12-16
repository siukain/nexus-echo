param(
    [Parameter(Mandatory)][int]$RootPid,
    [Parameter(Mandatory)][ValidateSet('estatico','movil')][string]$Perfil,
    [Parameter(Mandatory)][ValidateSet('anterior','nuevo')][string]$Version,
    [Parameter(Mandatory)][string]$Salida,
    [ValidateRange(1,86400)][int]$Segundos = 60,
    [ValidateRange(1,60)][int]$Intervalo = 1
)
$ErrorActionPreference = 'Stop'
if (Test-Path -LiteralPath $Salida) { throw 'La salida ya existe; use un archivo nuevo.' }
$rows = [System.Collections.Generic.List[object]]::new()
$end = [datetime]::UtcNow.AddSeconds($Segundos)
do {
    $now = [datetime]::UtcNow
    $all = @(); try { $all = @(Get-CimInstance Win32_Process -ErrorAction Stop) } catch { Write-Warning "No se pudo enumerar descendientes: $_" }
    $ids = [System.Collections.Generic.HashSet[int]]::new()
    [void]$ids.Add($RootPid)
    do {
        $changed = $false
        foreach ($item in $all) {
            if ($ids.Contains([int]$item.ParentProcessId) -and $ids.Add([int]$item.ProcessId)) { $changed = $true }
        }
    } while ($changed)
    foreach ($idProcess in $ids) {
        try {
            $p = Get-Process -Id $idProcess -ErrorAction Stop
            $rows.Add([pscustomobject]@{ utc=$now.ToString('o'); perfil=$Perfil; version=$Version; pid=$idProcess; inicio=$p.StartTime.ToUniversalTime().ToString('o'); nombre=$p.ProcessName; working_set_bytes=$p.WorkingSet64; privado_bytes=$p.PrivateMemorySize64; cpu_segundos=$p.TotalProcessorTime.TotalSeconds; estado='muestra' })
        } catch {
            $rows.Add([pscustomobject]@{ utc=$now.ToString('o'); perfil=$Perfil; version=$Version; pid=$idProcess; inicio=''; nombre=''; working_set_bytes=''; privado_bytes=''; cpu_segundos=''; estado='proceso_no_disponible' })
        }
    }
    if ([datetime]::UtcNow -lt $end) { Start-Sleep -Seconds $Intervalo }
} while ([datetime]::UtcNow -lt $end)
$rows | Export-Csv -LiteralPath $Salida -NoTypeInformation -Encoding UTF8
Write-Host 'INCONCLUSO: muestreo parcial; faltan GPU, audio, sincronía y verificación de procesos breves.'
