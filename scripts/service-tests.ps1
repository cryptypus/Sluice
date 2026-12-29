# Tests the real Windows service. Needs administrator rights.
#
#   scripts\service-tests.ps1 -Bin <folder with the built programs>
#
# The service is installed for manual start and limited to two test programs.
# Every part runs under the watchdog, which stops the service and removes all
# filters after 60 seconds at the latest. At the end nothing is left.
param([Parameter(Mandatory)][string]$Bin, [string]$Part, [string[]]$Skip = @())
$ErrorActionPreference = 'Stop'

# A folder with spaces shows whether the service path is quoted.
$dir = Join-Path $Bin 'service test'
$programs = Join-Path $dir 'programs'
$data = Join-Path $env:ProgramData 'Sluice'
$sluice = Join-Path $dir 'sluice.exe'
$a = Join-Path $programs 'probe-a.exe'
$b = Join-Path $programs 'probe-b.exe'
$target = "$(([Net.Dns]::GetHostAddresses('example.com') | Where-Object AddressFamily -eq 'InterNetwork')[0]):443"

function Check($what, $ok) {
    if ($ok) { "    ok      $what" } else { "    FAILED  $what"; $script:failed = $true }
}
function Reach($program) { & $program connect $target | Out-Null; $LASTEXITCODE -eq 0 }
# Windows PowerShell passes a list on as one object. The variable unrolls it, so
# that an empty list counts as nothing.
function Json {
    $text = & $sluice @args --json
    if ($LASTEXITCODE) { throw "sluice $args : $text" }
    $value = $text | ConvertFrom-Json
    $value
}
function Until($seconds, $test) {
    $end = (Get-Date).AddSeconds($seconds)
    do { if (& $test) { return $true }; Start-Sleep -Milliseconds 200 } while ((Get-Date) -lt $end)
    $false
}
function Internet { try { (Invoke-WebRequest https://example.com -UseBasicParsing -TimeoutSec 10).StatusCode -eq 200 } catch { $false } }

# Runs a command as the same person without administrator rights: the task
# scheduler gives it the limited token that normal programs have.
function AsUser($command) {
    $out = Join-Path $dir 'as-user.txt'
    Remove-Item $out -ErrorAction SilentlyContinue
    $code = "& { $command } *>&1 | Out-File '$out' -Encoding utf8; 'end' | Out-File '$out' -Append -Encoding utf8"
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))
    $action = New-ScheduledTaskAction -Execute powershell.exe -Argument "-NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand $encoded"
    $who = New-ScheduledTaskPrincipal -UserId ([Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive -RunLevel Limited
    Register-ScheduledTask 'Sluice test' -Action $action -Principal $who -Force | Out-Null
    try {
        Start-ScheduledTask 'Sluice test'
        [void](Until 20 { (Get-Content $out -ErrorAction SilentlyContinue | Select-Object -Last 1) -eq 'end' })
        (Get-Content $out -ErrorAction SilentlyContinue) -join "`n"
    } finally { Unregister-ScheduledTask 'Sluice test' -Confirm:$false }
}

$parts = [ordered]@{
    install = {
        & $sluice service install --manual --scope $programs
        $s = Get-CimInstance Win32_Service -Filter "Name='Sluice'"
        Check 'starts by hand only' ($s.StartMode -eq 'Manual')
        Check "path is quoted: $($s.PathName)" ($s.PathName.StartsWith('"'))
        # The part after S: is only about auditing.
        $acl = ((sc.exe sdshow Sluice) -join '') -replace 'S:\(.*$'
        $others = [regex]::Matches($acl, '\(A;;([A-Z]*);;;([A-Z]+)\)') | Where-Object { $_.Groups[2].Value -notin 'SY', 'BA' }
        $only = @($others).Count -eq 1 -and $others[0].Groups[2].Value -eq 'IU'
        # RP starts, WP stops, DC changes the service.
        Check "users may only ask for the state and start it: $acl" ($only -and $others[0].Groups[1].Value -notmatch '^(..)*(WP|DC|WD|WO|SD)')
        & $sluice service start
        Check 'answers' ((Json status).version)
        $owner = (Get-Acl $data).Owner
        $rules = (Get-Acl $data).Access | ForEach-Object { $_.IdentityReference.Value }
        Check "data folder is closed: $owner, $($rules -join ', ')" (-not ($rules -match 'Users|Everyone|INTERACTIVE'))
        Check 'no problems' (@((Json status).problems).Count -eq 0)
        $privileges = (sc.exe qprivs Sluice) -match 'Se\w+Privilege' | ForEach-Object { [regex]::Match($_, 'Se\w+Privilege').Value }
        Check "only two privileges: $($privileges -join ', ')" (@($privileges).Count -eq 2)
        $plan = (sc.exe qfailure Sluice) -join ' '
        Check 'restarts after 5, 30 and 120 seconds, then stays stopped' ($plan -match '5000 .*30000 .*120000 ')
        # The same way the app sends a change after the Windows prompt.
        $request = '{"cmd":"set_mode","args":{"mode":"ask"}}'
        & $sluice approve (-join ([Text.Encoding]::UTF8.GetBytes($request) | ForEach-Object { '{0:x2}' -f $_ })) | Out-Null
        Check 'an approved request is carried out' ((Json status).mode -eq 'ask')
        & $sluice mode block-chosen
    }
    user = {
        & $sluice service start
        $said = AsUser "
            '1 ' + [bool]((& '$sluice' status) -match 'Protection')
            & '$sluice' mode off; '2 ' + `$LASTEXITCODE
            & '$sluice' rules add allow --address 0.0.0.0/0; '3 ' + `$LASTEXITCODE
            & '$sluice' rules add block --program '$b'; '4 ' + `$LASTEXITCODE
            & '$sluice' service stop; '5 ' + `$LASTEXITCODE
            sc.exe config Sluice start= disabled; '6 ' + `$LASTEXITCODE
            try { [void](Get-ChildItem '$data' -ErrorAction Stop); '7 open' } catch { '7 closed' }
            try { [void](Get-Content '$data\sluice.db' -ErrorAction Stop); '8 open' } catch { '8 closed' }
            try { `$c = New-Object IO.Pipes.NamedPipeServerStream('Sluice', 'InOut', 254); '9 taken' } catch { '9 refused' }"
        Check 'may look' ($said -match '1 True')
        Check 'may not change the mode' ($said -match '2 5' -and (Json status).mode -eq 'block_chosen')
        Check 'may not allow an address for every program' ($said -match '3 5')
        Check 'may change rules as a member of the administrators' ($said -match '4 0')
        Check 'may not stop the service' ($said -match '5 1' -and (Json status).version)
        Check 'may not change the service' ($said -match '6 5')
        Check 'may not open the data' ($said -match '7 closed' -and $said -match '8 closed')
        Check 'may not add a pipe of the same name' ($said -match '9 refused')
        & $sluice undo
    }
    block = {
        & $sluice service start
        Check 'both connect before' ((Reach $a) -and (Reach $b))
        & $sluice rules add block --program $a
        Check 'blocked program' (-not (Reach $a))
        Check 'other program' (Reach $b)
        Check 'the attempt is in the history' (Until 5 { @(Json history --blocked).Count -gt 0 })
        $row = Until 5 { @(Json programs | Where-Object { $_.path -like '*probe-b.exe' -and $_.strip }).Count -eq 1 }
        Check 'the allowed program is in the list with its traffic' $row
        Check 'no program outside the test folder is in the list' (@(Json programs | Where-Object { $_.path -notlike "$programs*" }).Count -eq 0)
        & $sluice allow-everything
        Check 'allow everything' (Reach $a)
        Check 'no filters' ((Json status).filters -eq 0)
        & $sluice mode ask
        Check 'ask: a new program is blocked' (-not (Reach $b))
        Check 'ask: it waits for an answer' (Until 5 { @(Json waiting).Count -ge 1 })
        $p = Start-Process $b -ArgumentList 'repeat', $target, '4' -PassThru -WindowStyle Hidden
        & $sluice answer $b once
        Check 'allow once: connects' (Until 3 { Reach $b })
        $p.WaitForExit()
        Check 'allow once: ends with the program' (Until 6 { -not (Reach $b) })
        & $sluice mode block-chosen
    }
    crash = {
        & $sluice service start
        Check 'blocked before' (Until 5 { -not (Reach $a) })
        $old = (Get-CimInstance Win32_Service -Filter "Name='Sluice'").ProcessId
        Stop-Process -Id $old -Force
        Check 'connects right after the crash' (Until 2 { Reach $a })
        Check 'Windows starts it again, and the rule holds' (Until 20 { -not (Reach $a) })
        $new = (Get-CimInstance Win32_Service -Filter "Name='Sluice'").ProcessId
        Check "new process ($old, $new)" ($new -ne 0 -and $new -ne $old)
        & $sluice service stop
        Check 'connects after a normal stop' (Reach $a)
    }
    damage = {
        & $sluice service stop
        [IO.File]::WriteAllText("$data\sluice.db", 'broken ' * 1000)
        & $sluice service start
        $s = Json status
        Check 'starts in Off' ($s.mode -eq 'off')
        Check 'says so' (@($s.problems | Where-Object kind -eq 'database').Count -eq 1)
        Check 'keeps the damaged file' (@(Get-ChildItem $data -Filter '*damaged*').Count -eq 1)
        Check 'nothing is blocked' (Reach $a)
        & $sluice mode block-chosen
        Check 'the notice goes away with a new choice' (@((Json status).problems).Count -eq 0)
    }
    idle = {
        & $sluice service start
        $p = Get-Process -Id (Get-CimInstance Win32_Service -Filter "Name='Sluice'").ProcessId
        Start-Sleep 5
        $p.Refresh(); $cpu = $p.TotalProcessorTime.TotalMilliseconds; $t = Get-Date
        Start-Sleep 40
        $p.Refresh()
        $used = ($p.TotalProcessorTime.TotalMilliseconds - $cpu) / ((Get-Date) - $t).TotalMilliseconds * 100
        $mb = $p.PrivateMemorySize64 / 1MB; $ws = $p.WorkingSet64 / 1MB
        Check ('CPU {0:N2} % of one core' -f $used) ($used -lt 1)
        Check ('memory {0:N1} MB private, {1:N1} MB working set' -f $mb, $ws) ($mb -lt 50)
    }
    remove = {
        & $sluice service uninstall
        Check 'no service' (-not (Get-Service Sluice -ErrorAction SilentlyContinue))
        Check 'no data' (-not (Test-Path $data))
        & (Join-Path $dir 'sluice-rescue.exe') --check
        Check 'no filters' ($LASTEXITCODE -eq 0)
    }
}

if ($Part) {
    $script:failed = $false
    & $parts[$Part]
    exit [int]$script:failed
}

if (Get-Service Sluice -ErrorAction SilentlyContinue) { throw 'A Sluice service is already installed. Remove it first: sluice service uninstall' }
if (Test-Path $data) { throw "$data already exists. Look at it before you delete it." }
New-Item -ItemType Directory -Force $programs | Out-Null
'sluice.exe', 'sluice-service.exe', 'sluice-rescue.exe', 'sluice-watchdog.exe' | ForEach-Object { Copy-Item (Join-Path $Bin $_) $dir -Force }
$a, $b | ForEach-Object { Copy-Item (Join-Path $Bin 'sluice-probe.exe') $_ -Force }
$bad = 0
foreach ($name in $parts.Keys | Where-Object { $_ -notin $Skip }) {
    $name
    & (Join-Path $dir 'sluice-watchdog.exe') 60 powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $PSCommandPath -Bin $Bin -Part $name
    if ($LASTEXITCODE) { $bad++; "  part $name FAILED with $LASTEXITCODE" }
    if (-not (Internet)) { 'STOP: the internet does not work'; & (Join-Path $dir 'sluice-rescue.exe') --stop-service; $bad++; break }
}
# Whatever happened above, leave nothing behind.
if (Get-Service Sluice -ErrorAction SilentlyContinue) { & $sluice service uninstall }
"$bad parts failed. Internet works: $(Internet)"
exit $bad
