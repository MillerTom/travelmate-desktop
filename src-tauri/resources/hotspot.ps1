# Start or stop the Windows mobile hotspot. TRM_AP is on or off; name and password come from the
# environment so that they never show up in a process list.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$methods = [System.WindowsRuntimeSystemExtensions].GetMethods() |
    Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 }
$asOperation = $methods | Where-Object { $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } |
    Select-Object -First 1
$asAction = $methods | Where-Object { $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' } |
    Select-Object -First 1
$null = [Windows.Networking.Connectivity.NetworkInformation,Windows.Networking.Connectivity,ContentType=WindowsRuntime]
$null = [Windows.Networking.NetworkOperators.NetworkOperatorTetheringManager,Windows.Networking.NetworkOperators,ContentType=WindowsRuntime]
$resultType = [Windows.Networking.NetworkOperators.NetworkOperatorTetheringOperationResult]
function Wait-Operation($operation) {
    $task = $asOperation.MakeGenericMethod($resultType).Invoke($null, @($operation))
    $null = $task.Wait(30000)
    $task.Result
}
$internet = [Windows.Networking.Connectivity.NetworkInformation]::GetInternetConnectionProfile()
if ($null -eq $internet) { [Console]::Error.WriteLine('no internet connection to share'); exit 1 }
$manager = [Windows.Networking.NetworkOperators.NetworkOperatorTetheringManager]::CreateFromConnectionProfile($internet)
if ($env:TRM_AP -eq 'on') {
    $config = $manager.GetCurrentAccessPointConfiguration()
    $config.Ssid = $env:TRM_AP_SSID
    $config.Passphrase = $env:TRM_AP_KEY
    $null = $asAction.Invoke($null, @($manager.ConfigureAccessPointAsync($config))).Wait(30000)
    $result = Wait-Operation ($manager.StartTetheringAsync())
} else {
    $result = Wait-Operation ($manager.StopTetheringAsync())
}
if ("$($result.Status)" -ne 'Success') { [Console]::Error.WriteLine("hotspot: $($result.Status)"); exit 1 }
