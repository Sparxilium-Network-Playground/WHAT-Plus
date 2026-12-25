# Interactive setup for the WHAT Plus server on Windows (Docker Desktop, Linux containers).
# Same steps as setup.sh, but settings and data stay in this directory:
#   config\config.conf   created from config.conf.example, upgraded to the current config.version
#   secrets\discord-token, secrets\cf-tunnel-token
#   .env                 where the data folder is (this directory), Cloudflare Tunnel on/off
#   the admin key (from keys\*.pub) and the IP allowlist, stored in the database
#   optionally a Cloudflare Tunnel for agents outside the network (docker-compose.tunnel.yml)
#   builds and starts the service and shows the server fingerprint
#
# Usage, in this directory:
#   powershell -ExecutionPolicy Bypass -File .\setup.ps1
#   powershell -ExecutionPolicy Bypass -File .\setup.ps1 upgrade   (after git pull: no questions)
# Safe to re-run: press Enter to keep existing values.
param([string]$Mode = "")
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
# Text piped to and read from docker is UTF-8 (key comments may contain non-ASCII text).
$OutputEncoding = New-Object System.Text.UTF8Encoding $false
try { [Console]::OutputEncoding = $OutputEncoding } catch { }

$ConfigVersion = 1   # matches config::CONFIG_VERSION in the server
$Config = "config\config.conf"
$Example = "config\config.conf.example"
$Token = "secrets\discord-token"
$TunnelToken = "secrets\cf-tunnel-token"
if ($Mode -notin @("", "upgrade")) { Write-Host "Usage: .\setup.ps1 [upgrade]"; exit 2 }

function Bold($m) { Write-Host ""; Write-Host $m -ForegroundColor White }
function Ok($m) { Write-Host "  OK  " -ForegroundColor Green -NoNewline; Write-Host $m }
function Warn($m) { Write-Host "  !!  " -ForegroundColor Yellow -NoNewline; Write-Host $m }
function Fail($m) { Write-Host "  ERROR  $m" -ForegroundColor Red; exit 1 }
function AskYes($q, $default) {
    $hint = if ($default -eq "Y") { "[Y/n]" } else { "[y/N]" }
    $a = Read-Host "  $q $hint"
    if (-not $a) { $a = $default }
    return ($a -match '^[Yy]')
}
function Write-Utf8NoBom($path, $text) {
    [System.IO.File]::WriteAllText((Join-Path $PSScriptRoot $path), $text, (New-Object System.Text.UTF8Encoding $false))
}
# Srv ARGS: runs "whatplus-server setup ARGS" in a one-off container (same database)
function Srv { docker compose --progress quiet run --rm -T --no-deps server setup @args }
function StatusValue($key) {
    $line = Srv status | Where-Object { $_ -like "$key=*" } | Select-Object -First 1
    if ($line) { return $line.Substring($key.Length + 1) } else { return "" }
}
function LanAddress {
    $ip = Get-NetIPAddress -AddressFamily IPv4 -ErrorAction SilentlyContinue |
        Where-Object { $_.IPAddress -match '^(10|172|192)\.' -and $_.PrefixOrigin -ne 'WellKnown' -and $_.InterfaceAlias -notmatch 'vEthernet|WSL|Docker' } |
        Select-Object -First 1
    if ($ip) { return $ip.IPAddress } else { return "" }
}

if (-not (Get-Command docker -ErrorAction SilentlyContinue)) { Fail "Docker Desktop is not installed." }
cmd /c "docker info >nul 2>&1"
if ($LASTEXITCODE -ne 0) { Fail "Docker Desktop is not running. Start it and run this script again." }
if (-not (Test-Path $Example)) { Fail "$Example not found. Run this script from deploy\server of the project." }
foreach ($d in "data", "keys", "secrets") { New-Item -ItemType Directory -Force $d | Out-Null }

# ---- config.conf: create it, or upgrade it to $ConfigVersion -----------------
if (Test-Path $Config -PathType Container) {
    if ((Get-ChildItem $Config -Force | Measure-Object).Count -ne 0) { Fail "$Config is a directory with files in it. Move them out, remove it and run again." }
    Remove-Item $Config
    Warn "Removed ${Config}: it was a directory created by docker compose, not a file"
}
if (-not (Test-Path $Config)) {
    Write-Utf8NoBom $Config ((Get-Content $Example -Raw) -replace "`r`n", "`n")
    Ok "Created $Config from $Example"
}
$m = Select-String -Path $Config -Pattern '^config\.version=(\d+)' | Select-Object -First 1
if (-not $m) { Fail "config.version is missing in $Config." }
$version = [int]$m.Matches[0].Groups[1].Value
if ($version -gt $ConfigVersion) { Fail "$Config is version $version, newer than this script understands ($ConfigVersion). Run git pull first." }
if ($version -lt $ConfigVersion) { Fail "No upgrade step from config.version=$version." }

# ---- Cloudflare Tunnel (optional; docker-compose.tunnel.yml) -------------------
$WsPort = "33446"
$TunnelNet = "172.30.33.0/24"   # the network docker-compose.tunnel.yml creates for cloudflared
function EnvValue($key) {
    if (-not (Test-Path ".env")) { return "" }
    $line = Get-Content ".env" | Where-Object { $_ -like "$key=*" } | Select-Object -First 1
    if ($line) { return $line.Substring($key.Length + 1) } else { return "" }
}
# SaveEnv TUNNEL: writes .env; TUNNEL = $true makes docker compose include the tunnel file
function SaveEnv($tunnel) {
    $text = "WHATPLUS_DATA_HOST=.`n"
    if ($tunnel) { $text += "COMPOSE_PATH_SEPARATOR=:`nCOMPOSE_FILE=docker-compose.yml:docker-compose.tunnel.yml`n" }
    Write-Utf8NoBom ".env" $text
}
function TunnelOn { (EnvValue "COMPOSE_FILE") -like "*docker-compose.tunnel.yml*" }
# Older versions kept the tunnel token in .env and had no WHATPLUS_DATA_HOST.
$oldToken = EnvValue "CF_TUNNEL_TOKEN"
if ($oldToken -or (EnvValue "WHATPLUS_DATA_HOST") -ne ".") {
    $useTunnel = TunnelOn
    if ($oldToken -and -not (Test-Path $TunnelToken)) {
        Write-Utf8NoBom $TunnelToken $oldToken
        Ok "Moved the tunnel token from .env to $TunnelToken"
    }
    SaveEnv $useTunnel
    if ($oldToken -and $useTunnel) {
        # reading the token from a file needs a recent cloudflared
        docker compose pull -q cloudflared
        if ($LASTEXITCODE -ne 0) { Warn "Could not update the cloudflared image; the tunnel needs version 2025.4.0 or newer." }
    }
}
$oldToken = $null
# SetConf KEY VALUE: sets KEY in config.conf (uncommenting an example line if there is one)
function SetConf($key, $value) {
    $text = (Get-Content $Config -Raw) -replace "`r`n", "`n"
    $pattern = '(?m)^#?' + [regex]::Escape($key) + '=.*$'
    if ($text -match $pattern) { $text = $text -replace $pattern, "$key=$value" }
    else { if (-not $text.EndsWith("`n")) { $text += "`n" }; $text += "$key=$value`n" }
    Write-Utf8NoBom $Config $text
}
function ReadSecret($prompt) {
    $s = Read-Host $prompt -AsSecureString
    $b = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($s)
    try { return [Runtime.InteropServices.Marshal]::PtrToStringBSTR($b) }
    finally { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($b) }
}
function CheckTunnel {
    for ($i = 0; $i -lt 15; $i++) {
        if (((docker compose logs --since 2m cloudflared) -join "`n") -match 'Registered tunnel connection') {
            Ok "Cloudflare Tunnel connected."
            return
        }
        Start-Sleep -Seconds 2
    }
    Warn "cloudflared has not connected to Cloudflare yet. Its last log lines:"
    docker compose logs --no-log-prefix --tail=8 cloudflared 2>&1 | ForEach-Object { "      $_" }
    Write-Host "  `"Unauthorized`" or `"invalid token`" means the token is wrong: run setup again, step 6, and"
    Write-Host "  replace it. Full log:  docker logs --tail=40 whatplus-cloudflared"
}

function Installed { (Test-Path $Token) -and ((Get-Item $Token).Length -gt 0) -and (Test-Path "data\whatplus.db") }

if (Installed) {
    if (-not $Mode) {
        Bold "Existing installation found"
        Write-Host "    1) Upgrade  keep every setting and rebuild/restart the service (run git pull first)"
        Write-Host "    2) Setup    review or change the time zone, Discord token, admin keys, allowlist and"
        Write-Host "                Cloudflare Tunnel"
        while (-not $Mode) {
            $c = Read-Host "  Choose [1]"
            switch ($(if ($c) { $c } else { "1" })) { "1" { $Mode = "upgrade" } "2" { $Mode = "setup" } default { Warn "Type 1 or 2." } }
        }
    }
} elseif ($Mode -eq "upgrade") {
    Fail "Nothing to upgrade: the server is not set up yet. Run .\setup.ps1 without 'upgrade'."
} else { $Mode = "setup" }

if ($Mode -eq "setup") {
    # ---- 1. Time zone ----------------------------------------------------------
    Bold "1/7  Time zone"
    Write-Host "  Daily / weekly / monthly reports and their periods use this time zone (IANA name)."
    $current = ((Select-String -Path $Config -Pattern '^timezone=(.*)$').Matches | Select-Object -First 1).Groups[1].Value
    if (-not $current) { $current = "Asia/Taipei" }
    do {
        $tz = Read-Host "  Time zone [$current]"
        if (-not $tz) { $tz = $current }
        $valid = $tz -match '^[A-Za-z_]+(/[A-Za-z0-9_+-]+)*$'
        if (-not $valid) { Warn "Use a name like Asia/Taipei, Europe/London or UTC." }
    } until ($valid)
    Write-Utf8NoBom $Config (((Get-Content $Config -Raw) -replace "(?m)^timezone=.*$", "timezone=$tz") -replace "`r`n", "`n")
    Ok "timezone=$tz"

    # ---- 2. Discord bot token --------------------------------------------------
    Bold "2/7  Discord bot token"
    Write-Host '  Where to get it: https://discord.com/developers/applications -> your application -> "Bot"'
    Write-Host '  -> "Reset Token" -> "Copy". It looks like  MTIz...xyz.Gh1abc.AbCd...  (three parts with dots).'
    Write-Host '  Not the Application ID or Public Key from "General Information".'
    if ((Test-Path $Token) -and ((Get-Item $Token).Length -gt 0) -and -not (AskYes "A Discord token is already saved. Replace it?" "N")) {
        Ok "Keeping the existing token"
    } else {
        while ($true) {
            $secure = Read-Host "  Bot token (hidden)" -AsSecureString
            $plain = [Runtime.InteropServices.Marshal]::PtrToStringBSTR([Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure))
            if (-not $plain) { Warn "The token is required."; continue }
            if ($plain -notmatch '^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+$') {
                Warn "That does not look like a bot token (three parts separated by dots)."
                if (-not (AskYes "Use it anyway?" "N")) { continue }
            }
            break
        }
        Write-Utf8NoBom $Token $plain
        $plain = $null
        Ok "Saved $Token"
    }

    # ---- 3. Build --------------------------------------------------------------
    Bold "3/7  Building the image  (the first build takes several minutes)"
    docker compose build
    if ($LASTEXITCODE -ne 0) { Fail "docker compose build failed." }
    Ok "Image built"
    Ok "Server fingerprint: $(StatusValue fingerprint)"

    # ---- 4. Admin key ----------------------------------------------------------
    Bold "4/7  Admin key  (the Windows client app)"
    $SshDir = Join-Path $env:USERPROFILE ".ssh"
    Write-Host "  The client app logs in with an SSH key (ssh-ed25519). This step lists every public key in"
    Write-Host "      $SshDir\   *.pub and authorized_keys (the keys that may log in to this computer)"
    Write-Host "      $PSScriptRoot\keys\"
    Write-Host "  A file with several keys (one per line) shows each key separately; pick the one to use."
    Write-Host ""
    Write-Host "  To use a dedicated key instead, create it on the computer that runs the client:"
    Write-Host '      ssh-keygen -t ed25519 -f $env:USERPROFILE\.ssh\whatplus_admin -C "whatplus-admin"'
    Write-Host "  and copy whatplus_admin.pub (never the file without .pub) into $PSScriptRoot\keys\"

    # KeyLines: "label<TAB>line" for every line of the public key files (input of "setup check").
    # Files are read here on the host; the container only mounts keys\.
    function KeyLines {
        $sources = @()
        $sources += Get-ChildItem "keys" -File -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -like "*.pub" -or $_.Name -like "authorized_keys*" } |
            ForEach-Object { @{ Path = $_.FullName; Label = "keys\$($_.Name)" } }
        $sources += Get-ChildItem $SshDir -File -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -like "*.pub" -or $_.Name -like "authorized_keys*" } |
            ForEach-Object { @{ Path = $_.FullName; Label = "~\.ssh\$($_.Name)" } }
        $adminKeys = Join-Path $env:ProgramData "ssh\administrators_authorized_keys"
        if (Test-Path $adminKeys) { $sources += @{ Path = $adminKeys; Label = $adminKeys } }
        foreach ($s in $sources) {
            try { $lines = @(Get-Content -LiteralPath $s.Path -Encoding UTF8 -ErrorAction Stop) } catch { continue }
            for ($i = 0; $i -lt $lines.Count; $i++) {
                if ($lines[$i].Trim()) { "$($s.Label):$($i + 1)`t$($lines[$i])" }
            }
        }
    }
    function SrvCheck { $input | docker compose --progress quiet run --rm -T --no-deps server setup check }

    # ImportLine LABEL NAME LINE: copies a key from .ssh into keys\ (only the public key line)
    function ImportLine($label, $name, $line) {
        $base = $name -replace '[^A-Za-z0-9_-]', '_'
        if ($base -notmatch '[A-Za-z0-9]') { $base = "key" }
        $file = "keys\admin-$base.pub"
        $n = 2
        while (Test-Path $file) { $file = "keys\admin-$base-$n.pub"; $n++ }
        Write-Utf8NoBom $file "$line`n"
        Ok "Copied the public key from $label to $file"
    }

    function AddAdmin {
        while ($true) {
            $checked = @(KeyLines | SrvCheck | Where-Object { $_ })
            $seen = @{}
            $rows = @()
            $login = @{}
            foreach ($r in $checked) {
                $f = $r.Split("`t")
                if ($f[2] -match 'authorized_keys') { $login[$f[1]] = $true }
                # one row per key; the same key in several files is listed once
                if ($f[1] -ne "-") { if ($seen.ContainsKey($f[1])) { continue }; $seen[$f[1]] = $true }
                $rows += , $f
            }
            $new = @()
            Write-Host ""
            if ($rows.Count -eq 0) {
                Warn "No public keys found in $SshDir\ or $PSScriptRoot\keys\."
            } else {
                Write-Host "  Public keys found:"
                foreach ($f in $rows) {
                    switch ($f[0]) {
                        "new" {
                            $new += , $f
                            Write-Host ("    {0,2}) {1,-34} {2,-24} {3}" -f $new.Count, $f[2], $f[3], $f[1])
                        }
                        "unsupported" { Write-Host ("        {0,-34} (not usable: {1})" -f $f[2], $f[3]) }
                        default { Write-Host ("        {0,-34} {1,-24} already registered as {2}" -f $f[2], $f[3], $f[0]) }
                    }
                }
            }
            if ($new.Count -eq 0) {
                Warn "No ssh-ed25519 key that is not registered yet."
                $a = Read-Host "  Copy the .pub file into $PSScriptRoot\keys\ and press Enter to search again (or type s to skip)"
                if ($a -eq "s") { return $false }
                continue
            }
            Write-Host ""
            $n = Read-Host "  Which one is the client's admin key? [1-$($new.Count), Enter = search again, s = skip]"
            if ($n -eq "s") { return $false }
            if ($n -notmatch '^\d+$' -or [int]$n -lt 1 -or [int]$n -gt $new.Count) { continue }
            $f = $new[[int]$n - 1]
            if ($login.ContainsKey($f[1])) {
                Write-Host "  This key can also log in to this computer over SSH (it is in authorized_keys)."
                if (-not (AskYes "Use it as the WHAT Plus admin key too?" "Y")) { continue }
            }
            $default = if ($f[3] -ne "-") { $f[3] } else { "admin" }
            $name = Read-Host "  Name for this key [$default]"
            if (-not $name) { $name = $default }
            if (-not $f[2].StartsWith("keys\")) { ImportLine $f[2] $name $f[4] }
            Srv add-key $f[1] admin $name | Out-Null
            if ($LASTEXITCODE -eq 0) { Ok "Registered $($f[1]) as admin `"$name`""; return $true }
            Warn "Could not register the key; see the message above."
        }
    }
    $admins = [int](StatusValue admins)
    if ($admins -eq 0) {
        Write-Host ""
        Warn "Until an admin key is registered the server refuses every connection and sends nothing."
        if (-not (AddAdmin)) { Warn "Skipped. Run this script again or use the admin TUI (Import keys) later." }
    } else {
        Ok "$admins admin key(s) registered"
        if (AskYes "Register another admin key?" "N") { AddAdmin | Out-Null }
    }

    # ---- 5. Network allowlist --------------------------------------------------
    Bold "5/7  Network allowlist"
    Write-Host "  Only computers in these address ranges may connect (checked before the SSH handshake)."
    Write-Host "  An empty list refuses everything. Examples: 192.168.0.0/16 (every 192.168.x.x),"
    Write-Host "  192.168.1.0/24, 10.0.0.5 (a single computer)."
    Write-Host ""
    Warn "Docker Desktop: connections may reach the server from a Docker gateway address (for"
    Warn "example 172.17.0.1) instead of the real computer. If a client is refused, open the admin"
    Warn "TUI -> System status after it tries, and see the user guide (docs/INSTALL.md)."
    function AddRange($default) {
        $r = Read-Host "  Range [$default]"
        if (-not $r) { $r = $default }
        if ($r -in @("0.0.0.0/0", "::/0") -and -not (AskYes "$r allows EVERY address. Are you sure?" "N")) { return }
        Srv allow $r | Out-Null
        if ($LASTEXITCODE -eq 0) { Ok "Allowed $r" } else { Warn "Not added; see the message above." }
    }
    $allow = StatusValue allowlist
    if (-not $allow) {
        $lan = LanAddress
        $suggest = if ($lan -like "10.*") { "10.0.0.0/8" } elseif ($lan -like "172.*") { "172.16.0.0/12" } else { "192.168.0.0/16" }
        AddRange $suggest
    } else { Ok "Allowed: $($allow -replace ',', ', ')" }
    $lastRefused = StatusValue last_refused
    if ($lastRefused) {
        Warn "Last refused connection: $lastRefused"
        Write-Host "      If that was one of your computers (or an agent on this same Docker host), allow it."
    }
    while (AskYes "Add another range?" "N") { AddRange ($lastRefused -split ' ')[0] }
    # ---- 6. Agents outside your network (optional) -------------------------------
    Bold "6/7  Agents outside your network  (optional, Cloudflare Tunnel)"
    Write-Host "  Computers that are not on this network can upload through a Cloudflare Tunnel; no port is"
    Write-Host "  opened on your router. Only agent keys can log in that way (the client app stays on this"
    Write-Host "  network). Needs a domain on Cloudflare. Every step is described in docs/REMOTE-AGENT.md."
    $tunnelDefault = if (TunnelOn) { "Y" } else { "N" }
    if (AskYes "Let agents upload through a Cloudflare Tunnel?" $tunnelDefault) {
        SetConf "websocket.port" $WsPort
        SetConf "websocket.trustedProxies" $TunnelNet
        Ok "websocket.port=$WsPort, websocket.trustedProxies=$TunnelNet"
        if ((StatusValue allowlist) -like "*$TunnelNet*") { Ok "$TunnelNet is in the allowlist" }
        else {
            Srv allow $TunnelNet | Out-Null
            if ($LASTEXITCODE -eq 0) { Ok "Allowed $TunnelNet (the cloudflared container)" }
        }
        if ((Test-Path $TunnelToken) -and ((Get-Item $TunnelToken).Length -gt 0) -and -not (AskYes "A tunnel token is already saved. Replace it?" "N")) {
            Ok "Keeping the existing tunnel token"
        } else {
            Write-Host "  Where to get it: Cloudflare dashboard -> Zero Trust -> Networks -> Tunnels -> Create a tunnel"
            Write-Host "  -> Cloudflared -> Docker. Copy the long value after --token (it starts with eyJ)."
            while ($true) {
                $plainTunnel = ReadSecret "  Tunnel token (hidden)"
                # The whole "docker run ... --token eyJ..." command pasted: keep only the token.
                if ($plainTunnel -match '\s') {
                    $word = $plainTunnel -split '\s+' | Where-Object { $_.StartsWith("eyJ") } | Select-Object -First 1
                    if ($word) { $plainTunnel = $word }
                }
                if (-not $plainTunnel) { Warn "The token is required." }
                elseif ($plainTunnel -notmatch '^[A-Za-z0-9_=.+/-]+$') { Warn "That does not look like a tunnel token (one long word, no spaces)." }
                elseif ($plainTunnel.EndsWith(".access")) { Warn "That is an Access service token Client ID (it goes on agent computers), not the tunnel token." }
                elseif ($plainTunnel -match '^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$') { Warn "That is the tunnel ID, not the token. Copy the long value after --token." }
                elseif (-not $plainTunnel.StartsWith("eyJ")) {
                    Warn "Tunnel tokens start with eyJ; this one does not ($($plainTunnel.Length) characters)."
                    if (AskYes "Use it anyway?" "N") { break }
                }
                else { break }
            }
            Write-Utf8NoBom $TunnelToken $plainTunnel
            $plainTunnel = $null
            Ok "Saved $TunnelToken"
        }
        SaveEnv $true
        Ok "Saved .env (docker compose now also starts cloudflared)"
        Write-Host ""
        Write-Host "  In Cloudflare (details in docs/REMOTE-AGENT.md):"
        Write-Host "    1. Tunnel -> Public hostname: your hostname (e.g. whatplus.example.com),"
        Write-Host "       path empty, service URL http://server:$WsPort"
        Write-Host "       (older dashboard: service type HTTP, URL server:$WsPort)"
        Write-Host "    2. Access -> Service auth: create one service token per agent computer."
        Write-Host "    3. Access -> Applications -> Self-hosted, the same hostname; policy action `"Service Auth`","
        Write-Host "       include those service tokens."
        Write-Host "  Then on each agent computer run setup again and enter the hostname and its token."
    } elseif ((TunnelOn) -or (Select-String -Path $Config -Pattern '^websocket\.' -Quiet)) {
        $text = ((Get-Content $Config -Raw) -replace "`r`n", "`n") -replace '(?m)^websocket\.', '#websocket.'
        Write-Utf8NoBom $Config $text
        SaveEnv $false
        Ok "Turned off: the WebSocket entry is disabled and cloudflared will be removed"
    } else { Ok "Not used" }
}

# ---- 7. Start ------------------------------------------------------------------
if ($Mode -eq "setup") {
    Bold "7/7  Starting the service"
    if (-not (AskYes "Start (or restart) the service now?" "Y")) {
        Write-Host ""
        Write-Host "  Start it later with:  docker compose up -d --force-recreate --remove-orphans"
        exit 0
    }
    docker compose up -d --force-recreate --remove-orphans
} else {
    Bold "Upgrading"
    docker compose up -d --build --force-recreate --remove-orphans
}
if ($LASTEXITCODE -ne 0) { Fail "docker compose failed." }

Write-Host -NoNewline "  Waiting for the SSH service "
for ($i = 0; $i -lt 30; $i++) {
    $logs = (docker compose logs --since 2m server) -join "`n"
    if ($logs -match 'SSH service listening') {
        Write-Host ""
        Ok "The service is running."
        Write-Host ""
        Write-Host "  Server fingerprint (compare it when the client or an agent connects the first time):"
        Write-Host ""
        Write-Host "      $(StatusValue fingerprint)"
        if ($logs -match 'Discord rejected') { Warn "Discord rejected the bot token. Run this script again and replace it." }
        if (TunnelOn) { CheckTunnel }
        if ($Mode -ne "setup") { exit 0 }
        Write-Host ""
        Write-Host "  Next:"
        Write-Host "    - Windows client: connect to $(LanAddress) port 33445 with the admin key,"
        Write-Host "      compare the fingerprint above, then add Discord channels and schedules."
        Write-Host "    - Each computer to track: run deploy\agent\setup.ps1 (Windows) or setup.sh (Linux)."
        Write-Host "      Outside this network: use the Cloudflare Tunnel hostname (docs/REMOTE-AGENT.md)."
        Write-Host "    - Settings on this server later:  docker exec -it whatplus-server whatplus-server admin"
        exit 0
    }
    Write-Host -NoNewline "."
    Start-Sleep -Seconds 2
}
Write-Host ""
Warn "The service did not start within 60 seconds. Recent log:"
docker compose logs --tail=40 server
exit 1
