# Installs CodeMozo on Windows.
#
#   irm https://raw.githubusercontent.com/attentions-ai/CodeMozo/main/install.ps1 | iex
#
# It finds the built binary in the newest release, checks the download against the release's
# SHA256SUMS, puts codemozo.exe in %LOCALAPPDATA%\Programs\codemozo, and adds that folder to the
# PATH of your user. It says what it will do before it does it. It needs no administrator.
#
# Two settings, both optional:
#   $env:CODEMOZO_VERSION   a version to install, as 0.1.3, in place of the newest
#   $env:CODEMOZO_INSTALL   the folder to put the program in
#
# On macOS and Linux use install.sh.

# All of it is in one function, which is called on the last line. So a script that arrives only in
# part runs nothing, and nothing that it sets stays in your window.
function Install-CodeMozo {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    # Windows PowerShell 5 does not offer the TLS that github.com asks for, unless it is told to.
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $repo = 'attentions-ai/CodeMozo'

    $chip = $env:PROCESSOR_ARCHITECTURE
    if ($env:PROCESSOR_ARCHITEW6432) { $chip = $env:PROCESSOR_ARCHITEW6432 }
    # Windows on ARM runs the x86-64 binary too.
    if ($chip -ne 'AMD64' -and $chip -ne 'ARM64') {
        throw "install.ps1: there is no built binary for the chip $chip. Build it from source: https://github.com/$repo#quick-start"
    }
    $target = 'x86_64-pc-windows-msvc'

    $version = $env:CODEMOZO_VERSION
    if (-not $version) {
        # The page of the newest release sends on to the page of its tag, as .../releases/tag/v0.1.3
        try {
            $request = [Net.WebRequest]::Create("https://github.com/$repo/releases/latest")
            $request.Method = 'HEAD'
            $response = $request.GetResponse()
            $newest = $response.ResponseUri.AbsoluteUri
            $response.Close()
        } catch {
            throw "install.ps1: cannot reach github.com to find the newest version. Say one as `$env:CODEMOZO_VERSION = '0.1.3'. $($_.Exception.Message)"
        }
        $version = ($newest -split '/')[-1]
    }
    $version = "$version" -replace '^v', ''
    if ($version -notmatch '^[0-9A-Za-z.+-]+$') {
        throw "install.ps1: '$version' is not a version. Say one as `$env:CODEMOZO_VERSION = '0.1.3'"
    }

    $folder = $env:CODEMOZO_INSTALL
    if (-not $folder) { $folder = Join-Path $env:LOCALAPPDATA 'Programs\codemozo' }
    $name = "codemozo-$version-$target"
    $from = "https://github.com/$repo/releases/download/v$version"
    $program = Join-Path $folder 'codemozo.exe'

    Write-Host "CodeMozo $version for $target"
    Write-Host "  download  $from/$name.zip"
    Write-Host "  install   $program"

    $work = Join-Path ([IO.Path]::GetTempPath()) ('codemozo-install-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force $work | Out-Null
    try {
        $zip = Join-Path $work "$name.zip"
        $sums = Join-Path $work 'SHA256SUMS'
        try {
            Invoke-WebRequest -UseBasicParsing -Uri "$from/$name.zip" -OutFile $zip
        } catch {
            throw "install.ps1: cannot download $from/$name.zip. The releases are at https://github.com/$repo/releases"
        }
        try {
            Invoke-WebRequest -UseBasicParsing -Uri "$from/SHA256SUMS" -OutFile $sums
        } catch {
            throw "install.ps1: cannot download $from/SHA256SUMS, so the download cannot be checked. Nothing was installed"
        }

        $wanted = $null
        foreach ($line in Get-Content $sums) {
            $parts = $line.Trim() -split '\s+'
            if ($parts.Count -ge 2 -and $parts[1].TrimStart('*') -eq "$name.zip") { $wanted = $parts[0] }
        }
        if (-not $wanted) {
            throw "install.ps1: SHA256SUMS does not name $name.zip, so the download cannot be checked. Nothing was installed"
        }
        $got = (Get-FileHash -Algorithm SHA256 $zip).Hash
        if ($got -ne $wanted) {
            throw 'install.ps1: the download does not match its checksum. Nothing was installed'
        }

        Expand-Archive $zip -DestinationPath $work
        $unpacked = Join-Path (Join-Path $work $name) 'codemozo.exe'
        if (-not (Test-Path $unpacked)) {
            throw 'install.ps1: the archive does not hold the program. Nothing was installed'
        }
        New-Item -ItemType Directory -Force $folder | Out-Null
        try {
            Move-Item -Force $unpacked $program
        } catch {
            throw "install.ps1: cannot write $program. If an assistant is running CodeMozo, close it and run this again. $($_.Exception.Message)"
        }
    } finally {
        Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
    }

    $said = & $program --version
    if ($LASTEXITCODE -ne 0) { throw "install.ps1: $program is there but does not start" }
    Write-Host "Installed $said."

    # The PATH of the user, which every new window gets. The folder is added once.
    $mine = [Environment]::GetEnvironmentVariable('Path', 'User')
    $folders = @("$mine" -split ';' | Where-Object { $_ })
    if ($folders -notcontains $folder) {
        [Environment]::SetEnvironmentVariable('Path', (($folders + $folder) -join ';'), 'User')
        Write-Host ''
        Write-Host "Added $folder to the PATH of your user. Open a new PowerShell window to use it by name."
    }
    # This window too
    if (@($env:Path -split ';') -notcontains $folder) { $env:Path = "$env:Path;$folder" }

    Write-Host ''
    Write-Host 'Next:'
    Write-Host '  codemozo index C:\code    # map the folder that holds your repositories'
    Write-Host '  codemozo install          # set up Claude Code and Codex'
}

Install-CodeMozo
