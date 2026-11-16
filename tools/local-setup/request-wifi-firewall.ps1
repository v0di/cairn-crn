$ErrorActionPreference='Stop'
$ruleScript=Join-Path $PSScriptRoot 'allow-wifi-firewall.ps1'
$project=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$root=Join-Path ([Environment]::GetFolderPath('UserProfile')) 'AppData\Local\CairnWallet\LocalSetup\regtest'
$id=[Guid]::NewGuid().ToString('N')
Write-Output 'Approve the Windows administrator prompt for the single Cairn local-subnet HTTPS rule. No network profile is changed.'
Start-Process -FilePath 'powershell.exe' -Verb RunAs -WindowStyle Hidden -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-File',('"'+$ruleScript+'"'),'-DataDirectory',('"'+$root+'"'),'-RequestId',$id) -Wait
$recordFile=Join-Path $project 'evidence\setup\wifi-elevated-firewall.json'
if(-not (Test-Path -LiteralPath $recordFile)){throw 'The administrator step did not produce a result. No success is assumed.'}
$result=Get-Content -LiteralPath $recordFile -Raw|ConvertFrom-Json
if($result.requestId -ne $id){throw 'The administrator step did not finish this request. No success is assumed.'}
$result|ConvertTo-Json
if(-not $result.appliedAndVerified){throw ('Firewall was not enabled: '+$result.error)}
Write-Output 'Wi-Fi firewall rule added and verified.'
