function Test-CairnFirewallScope {
    param($Rule,$AddressFilter,$PortFilter,$Settings)
    try {
        $parts=$Settings.subnet.Split('/')
        if($parts.Count -ne 2){return $false}
        $prefix=[int]$parts[1]
        if($prefix -lt 8 -or $prefix -gt 30){return $false}
        $mask=for($i=0;$i -lt 4;$i++){$bits=[Math]::Max(0,[Math]::Min(8,$prefix-8*$i));[int](256-[Math]::Pow(2,8-$bits))}
        $dotted=$parts[0]+'/'+($mask -join '.')
        $local=@($AddressFilter.LocalAddress);$remote=@($AddressFilter.RemoteAddress);$ports=@($PortFilter.LocalPort)
        return ([int]$Rule.Enabled -eq 1 -and [int]$Rule.Action -eq 2 -and [int]$Rule.Direction -eq 1 -and [int]$Rule.EdgeTraversalPolicy -eq 0 -and $Rule.Group -eq 'Cairn Wallet Wi-Fi' -and $local.Count -eq 1 -and $local[0] -eq $Settings.address -and $remote.Count -eq 1 -and $remote[0] -in @($Settings.subnet,$dotted) -and $ports.Count -eq 1 -and [string]$ports[0] -eq [string]$Settings.httpsPort -and [string]$PortFilter.Protocol -in @('TCP','6'))
    }catch{return $false}
}
