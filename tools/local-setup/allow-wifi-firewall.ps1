param([switch]$Remove,[string]$DataDirectory,[string]$RequestId='manual')
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'firewall-scope.ps1')
$project=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$recordFile=Join-Path $project 'evidence\setup\wifi-elevated-firewall.json'
$result=[ordered]@{requestId=$RequestId;appliedAndVerified=$false;removed=$false}
try {
    $identity=[Security.Principal.WindowsIdentity]::GetCurrent()
    $principal=[Security.Principal.WindowsPrincipal]::new($identity)
    if(-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)){throw 'Windows administrator approval is required. Open Allow Wi-Fi.cmd; no firewall change was made.'}
    $name='Cairn-Wallet-Regtest-WiFi'
    $group='Cairn Wallet Wi-Fi'
    $existing=Get-NetFirewallRule -Name $name -ErrorAction SilentlyContinue
    if($existing -and $existing.Group -ne $group){throw 'Rule name is used by a different application; it was preserved'}
    if($Remove){
        if($existing){Remove-NetFirewallRule -Name $name -ErrorAction Stop}
        $result.removed=$true
    }else{
        if(-not $DataDirectory){$DataDirectory=Join-Path ([Environment]::GetFolderPath('UserProfile')) 'AppData\Local\CairnWallet\LocalSetup\regtest'}
        $node=Join-Path $project 'var\runtime\node-v26.13.1-win-x64\node.exe'
        $transport=& $node (Join-Path $PSScriptRoot 'wifi.mjs') show $DataDirectory
        if($LASTEXITCODE -ne 0){throw 'Validate Wi-Fi configuration before changing the firewall'}
        $settings=$transport|ConvertFrom-Json
        if($settings.mode -ne 'wifi'){throw 'Enable Wi-Fi first'}
        if($existing){Remove-NetFirewallRule -Name $name -ErrorAction Stop}
        New-NetFirewallRule -Name $name -DisplayName 'Cairn wallet - private subnet HTTPS' -Group $group -Direction Inbound -Action Allow -Protocol TCP -LocalAddress $settings.address -LocalPort $settings.httpsPort -RemoteAddress $settings.subnet -Profile Any -EdgeTraversalPolicy Block -ErrorAction Stop | Out-Null
        $created=Get-NetFirewallRule -Name $name -ErrorAction Stop
        $addressFilter=$created|Get-NetFirewallAddressFilter
        $portFilter=$created|Get-NetFirewallPortFilter
        if(-not (Test-CairnFirewallScope $created $addressFilter $portFilter $settings)){throw 'The installed firewall rule differs from the requested narrow scope'}
        $result.appliedAndVerified=$true
        $result.rule=$name;$result.localAddress=$settings.address;$result.port=$settings.httpsPort;$result.remoteSubnet=$settings.subnet
    }
}catch{$result.error=$_.Exception.Message}
$serialized=$result|ConvertTo-Json -Depth 5
[IO.File]::WriteAllText($recordFile,$serialized,[Text.UTF8Encoding]::new($false))
Write-Output $serialized
if(-not $result.appliedAndVerified -and -not $result.removed){exit 1}
