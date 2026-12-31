# Checks on Windows that nothing leaves over the normal connection when TorBoard
# keeps to a VPN that drops. Needs WireGuard for Windows and an administrator.
# It starts a VPN that leads nowhere, and only for the made-up address below.
#
#   cargo build -p torboard-cli; cargo build -p torboard-device --example send
#   tests/vpn-windows.ps1
$ErrorActionPreference = "Stop"
$target = Join-Path $PSScriptRoot "../target/debug"
$work = (New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) "tbvpn$PID")).FullName
$wireguard = "$env:ProgramFiles\WireGuard"
$to = "203.0.113.10"
$vpn = "tbtest"
$script:failed = $false
$normal = Get-NetAdapter -InterfaceIndex (Find-NetRoute -RemoteIPAddress 1.1.1.1 | Select-Object -First 1).InterfaceIndex

function Up {
    $key = & "$wireguard\wg.exe" genkey
    $other = & "$wireguard\wg.exe" genkey | & "$wireguard\wg.exe" pubkey
    # Packets go in, and wait for an answer that never comes.
    Set-Content "$work\$vpn.conf" "[Interface]`nPrivateKey = $key`nAddress = 10.8.0.2/24`n[Peer]`nPublicKey = $other`nAllowedIPs = 203.0.113.0/24`nEndpoint = 127.0.0.1:9`n"
    & "$wireguard\wireguard.exe" /installtunnelservice "$work\$vpn.conf" | Out-Null
    foreach ($n in 1..100) {
        if (Get-NetIPAddress -InterfaceAlias $vpn -AddressFamily IPv4 -AddressState Preferred -ErrorAction SilentlyContinue) { return }
        Start-Sleep -Milliseconds 200
    }
    throw "the VPN did not start"
}

function Drop {
    & "$wireguard\wireguard.exe" /uninstalltunnelservice $vpn | Out-Null
    foreach ($n in 1..100) {
        if (-not (Get-NetAdapter -Name $vpn -ErrorAction SilentlyContinue)) { return }
        Start-Sleep -Milliseconds 100
    }
    throw "the VPN did not stop"
}

# Runs a program, drops the VPN after a third of the time, and counts the
# packets that the VPN and the normal connection carried.
function Watch-Drop([int]$seconds, [string]$program, [string[]]$words) {
    pktmon stop 2>&1 | Out-Null
    pktmon filter remove | Out-Null
    pktmon filter add torboard -i $to | Out-Null
    pktmon start --capture --comp nics --pkt-size 0 --file-name "$work\seen.etl" | Out-Null
    $run = Start-Process $program $words -PassThru -NoNewWindow -RedirectStandardOutput "$work\run.log" -RedirectStandardError "$work\run.err"
    Start-Sleep ($seconds / 3)
    Drop
    Start-Sleep ($seconds * 2 / 3)
    # Stop watching first: see vpn.sh about what happens after closing.
    pktmon stop | Out-Null
    if (-not $run.HasExited) { $run.Kill(); $run.WaitForExit() }
    pktmon etl2txt "$work\seen.etl" --out "$work\seen.txt" | Out-Null
    # Packets inside the VPN have no hardware address in front. WireGuard's own
    # count is no help, because it leaves out those that wait for an answer.
    $seen = @(Select-String -Path "$work\seen.txt" -SimpleMatch "> $to")
    $script:leaks = @($seen | Where-Object { $_.Line -match "ethertype|$([regex]::Escape($normal.MacAddress))" })
    $script:through = $seen.Count - $leaks.Count
    Write-Host "For example:"
    $seen | Select-Object -First 1 -Last 1 | ForEach-Object { Write-Host "  $($_.Line.Trim())" }
}

function Judge([string]$name) {
    if ($through -gt 10 -and $leaks.Count -eq 0) { Write-Host "PASS  ${name}: $through packets over the VPN, none beside it" }
    else {
        Write-Host "FAIL  ${name}: $through packets over the VPN, $($leaks.Count) beside it"
        $leaks | Select-Object -First 5 | ForEach-Object { Write-Host $_.Line }
        $script:failed = $true
    }
    Get-Content "$work\run.log", "$work\run.err" | Select-Object -Last 15 | Write-Host
}

try {
    Up; Watch-Drop 12 "$target/examples/send.exe" @("${to}:4001", "30", $vpn); Judge "one socket"
    & "$target/torboard.exe" --home "$work\home" account create 2>&1 | Out-Null
    $peers = 4001..4040 | ForEach-Object { "--peer"; "/ip4/$to/udp/$_/quic-v1" }
    Up; Watch-Drop 24 "$target/torboard.exe" (@("--home", "$work\home", "run", "--sync-every", "2", "--only-device", $vpn) + $peers); Judge "TorBoard"
    # Without the setting it must leak, or this test proves nothing.
    Up; Watch-Drop 12 "$target/examples/send.exe" @("${to}:4001", "30")
    if ($leaks.Count -gt 0) { Write-Host "PASS  the test does notice a leak ($($leaks.Count) packets without the setting)" }
    else { Write-Host "FAIL  the test cannot see leaks"; Get-Content "$work\seen.txt" | Select-Object -First 20 | Write-Host; $script:failed = $true }
} finally {
    & "$wireguard\wireguard.exe" /uninstalltunnelservice $vpn 2>&1 | Out-Null
    pktmon stop 2>&1 | Out-Null
    pktmon filter remove 2>&1 | Out-Null
}
exit [int]$failed
