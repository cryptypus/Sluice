# Runs the service in a console for tests of the app. Needs administrator
# rights. It is limited to the programs in <Work>\programs, and the watchdog
# ends it and removes all filters after at most 60 seconds.
param([Parameter(Mandatory)][string]$Bin, [Parameter(Mandatory)][string]$Work, [int]$Seconds = 60, [switch]$KeepApproval)
$env:SLUICE_DEV_PIPE = '\\.\pipe\sluice-dev'
$programs = Join-Path $Work 'programs'
$data = Join-Path $Work 'data'
New-Item -ItemType Directory -Force $programs, $data | Out-Null
Remove-Item "$Work\stop" -ErrorAction SilentlyContinue
$job = Start-Process "$Bin\sluice-watchdog.exe" -NoNewWindow -PassThru -ArgumentList @(
    $Seconds, "`"$Bin\sluice-service.exe`"", 'console', '--data', "`"$data`"", '--pipe', $env:SLUICE_DEV_PIPE, '--scope', "`"$programs`"")
if (-not $KeepApproval) {
    # Nobody is there to click on the Windows prompt during tests.
    foreach ($i in 1..50) {
        & "$Bin\sluice.exe" settings --admin-approval false 2>&1 | Out-Null
        if ($LASTEXITCODE -eq 0) { break }
        Start-Sleep -Milliseconds 200
    }
}
# A file named "stop" ends it early. The watchdog cleans up either way.
while (-not $job.WaitForExit(200)) {
    if (Test-Path "$Work\stop") {
        Get-CimInstance Win32_Process -Filter "ParentProcessId=$($job.Id) AND Name='sluice-service.exe'" | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
        $job.WaitForExit()
    }
}
