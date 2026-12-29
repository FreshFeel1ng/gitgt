param([Parameter(Mandatory=$true)][string]$DevName, [Parameter(Mandatory=$true)][string]$DevIdentifier, [Parameter(Mandatory=$true)][string]$DevExecutable)
$ErrorActionPreference = 'Stop'
$roots = @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall', 'HKCU:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall')
foreach ($root in $roots) {
    if (-not (Test-Path -LiteralPath $root)) { continue }
    $entries = Get-ChildItem -LiteralPath $root | ForEach-Object { Get-ItemProperty -LiteralPath $_.PSPath } | Where-Object { $_.DisplayName -ceq $DevName }
    foreach ($entry in $entries) {
        # Tauri NSIS registers the exact product name/identifier and its own uninstaller.
        if ($entry.PSChildName -cne $DevName -and $entry.PSChildName -cne $DevIdentifier) {
            throw "Unexpected registration for $DevName. Check the installed application before cleaning."
        }
        $command = $entry.UninstallString
        if ($command -match '^"([^"]+\.exe)"$') { $uninstaller = $Matches[1] }
        elseif ($command -match '^([A-Za-z]:\\.*\.exe)$') { $uninstaller = $Matches[1] }
        else { throw "Unexpected uninstall command for $DevName" }
        if ((Split-Path -Leaf $uninstaller) -ine 'uninstall.exe' -or -not (Test-Path -LiteralPath $uninstaller -PathType Leaf)) {
            throw "Missing or unexpected uninstaller for $DevName"
        }
        $directory = Split-Path -Parent $uninstaller
        if ($entry.InstallLocation -and [IO.Path]::GetFullPath($entry.InstallLocation).TrimEnd('\') -ine [IO.Path]::GetFullPath($directory).TrimEnd('\')) {
            throw "Unexpected install directory for $DevName"
        }
        # Older Dev packages used the Cargo executable name shared with production.
        $candidates = @("$DevName.exe", $DevExecutable) | ForEach-Object { Join-Path $directory $_ }
        $installed = @($candidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf })
        if ($installed.Count -ne 1 -or (Get-Item -LiteralPath $installed[0]).VersionInfo.ProductName -cne $DevName) {
            throw "Cannot verify the installed application for $DevName"
        }
        $executable = $installed[0]
        $processName = [IO.Path]::GetFileNameWithoutExtension($executable)
        $running = @(Get-Process -Name $processName -ErrorAction SilentlyContinue)
        # Some NSIS uninstallers act on a process name. Do not start one with an ambiguous target.
        if ($running | Where-Object { $_.Path -ine $executable }) {
            throw "Another application uses the executable name $processName. Skipping $DevName removal."
        }
        foreach ($app in $running) {
            if (-not $app.CloseMainWindow() -or -not $app.WaitForExit(30000)) { throw "Quit $DevName normally before cleaning local packages" }
        }
        $result = Start-Process -FilePath $uninstaller -ArgumentList '/S' -Wait -PassThru
        if ($result.ExitCode -ne 0 -or (Test-Path -LiteralPath $entry.PSPath)) { throw "Uninstall failed for $DevName" }
        Write-Output "Uninstalled $DevName"
    }
}
