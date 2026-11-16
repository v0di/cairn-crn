$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'firewall-scope.ps1')
$settings=[pscustomobject]@{address='192.168.50.10';subnet='192.168.50.0/24';httpsPort=39491}
$rule=[pscustomobject]@{Enabled=[uint16]1;Action=[uint16]2;Direction=[uint16]1;EdgeTraversalPolicy=[uint16]0;Group='Cairn Wallet Wi-Fi'}
$address=[pscustomobject]@{LocalAddress='192.168.50.10';RemoteAddress='192.168.50.0/24'}
$port=[pscustomobject]@{Protocol='TCP';LocalPort='39491'}
$checks=0
if(-not (Test-CairnFirewallScope $rule $address $port $settings)){throw 'Canonical CIDR rejected'};$checks++
$address.RemoteAddress='192.168.50.0/255.255.255.0'
if(-not (Test-CairnFirewallScope $rule $address $port $settings)){throw 'Windows subnet-mask representation rejected'};$checks++
foreach($case in @(@('address','RemoteAddress','Any'),@('address','LocalAddress','Any'),@('address','RemoteAddress',@('192.168.50.0/24','10.0.0.0/8')),@('rule','Enabled',2),@('rule','Action',4),@('rule','Direction',2),@('rule','EdgeTraversalPolicy',1),@('rule','Group','Other program'),@('port','LocalPort','Any'),@('port','Protocol','UDP'))){
    $object=switch($case[0]){'address'{$address};'rule'{$rule};'port'{$port}}
    $field=$case[1];$old=$object.$field;$object.$field=$case[2]
    if(Test-CairnFirewallScope $rule $address $port $settings){throw ('Overbroad scope accepted: '+$field)}
    $object.$field=$old;$checks++
}
@{checked=$checks;allPassed=$true}|ConvertTo-Json -Compress
