$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding $false
Add-Type -AssemblyName System.Drawing
$found = @{}
function Add-App($name, $path) {
  if (-not $path -or -not $path.EndsWith('.exe') -or $path.StartsWith($env:windir, 'OrdinalIgnoreCase')) { return }
  # As it is spelled on disk: xray's matching is case-sensitive.
  $real = $null
  $real = @([IO.Directory]::GetFiles([IO.Path]::GetDirectoryName($path), [IO.Path]::GetFileName($path)))[0]
  if (-not $real) { return }
  $id = [IO.Path]::GetFileNameWithoutExtension($real)
  if ($id -match '^(unins|uninst|setup|install|update$|leonida|xray$|chrome_proxy$|msedge_proxy$)' -or $name -match 'uninstall') { return }
  if ($found.ContainsKey($id.ToLower())) { return }
  if (-not $name) { $name = [Diagnostics.FileVersionInfo]::GetVersionInfo($real).FileDescription }
  $name = ([string]$name).Trim() -replace '\.exe$', ''
  if (-not $name.Trim([char]0x2800, ' ')) { $name = $id }
  $icon = $null
  $i = [Drawing.Icon]::ExtractAssociatedIcon($real)
  if ($i) {
    $m = New-Object IO.MemoryStream
    $i.ToBitmap().Save($m, [Drawing.Imaging.ImageFormat]::Png)
    $icon = [Convert]::ToBase64String($m.ToArray())
  }
  $found[$id.ToLower()] = [pscustomobject]@{ id = $id; name = $name; icon = $icon }
}
$shell = New-Object -ComObject WScript.Shell
$menus = 'CommonPrograms', 'Programs', 'CommonDesktopDirectory', 'Desktop' | ForEach-Object { [Environment]::GetFolderPath($_) }
foreach ($f in Get-ChildItem -LiteralPath $menus -Recurse -Filter *.lnk) {
  $l = $shell.CreateShortcut($f.FullName)
  $target = $l.TargetPath
  # Discord and others start through an updater.
  if ($l.Arguments -match '--processStart[ =]"?([^"\s]+\.exe)') {
    $dir = [IO.Path]::GetDirectoryName($target)
    $target = (Get-ChildItem -Path (Join-Path $dir ('app-*\' + $Matches[1])) | Sort-Object LastWriteTime | Select-Object -Last 1).FullName
  }
  Add-App $f.BaseName $target
}
foreach ($p in Get-Process) { if ($p.MainWindowHandle -ne 0) { Add-App $p.Description $p.Path } }
ConvertTo-Json -Compress -InputObject @($found.Values | Sort-Object name)
