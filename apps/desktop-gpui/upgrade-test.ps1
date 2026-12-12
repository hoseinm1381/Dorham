# Windows PowerShell 7 x64. Invoke through verify.mjs --window --upgrade.
# No production profile, Tauri process, installer, startup key or voice session.
# The harness owns the Go process, its database and the disposable temp tree.
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or ![Environment]::Is64BitProcess -or !$env:DORHAM_FIXTURE_PROFILE -or
    $env:DORHAM_FIXTURE_PASSWORD -notmatch '^[a-f0-9-]{36}$') {
    throw 'Use verify.mjs to supply a disposable Windows fixture.'
}
$fixture = [IO.Path]::GetFullPath($env:DORHAM_FIXTURE_PROFILE)
$base = [IO.Path]::GetDirectoryName($fixture)
if ([IO.Path]::GetFileName($fixture) -cne 'gpui' -or
    [IO.Path]::GetFileName($base) -cnotmatch '^dorham-gpui-[a-zA-Z0-9]{6}$' -or
    [IO.Path]::GetDirectoryName($base) -ine [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -or
    ((Get-Item -LiteralPath $base).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Refusing to use a profile outside the active temporary harness directory.'
}
$artifacts = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../artifacts/v250'))
$runtime = Join-Path $artifacts 'migration-candidate'
$binary = Get-Item -LiteralPath (Join-Path $runtime 'Dorham-Upgrade-Check.exe')
foreach ($item in @((Get-Item -LiteralPath $artifacts), (Get-Item -LiteralPath $runtime), $binary)) {
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unexpected candidate path.' }
}
$version = $binary.VersionInfo
if (!$version.IsPreRelease -or $version.ProductName -cne 'Dorham' -or
    $version.ProductVersion -cnotmatch '^2\.5\.0-alpha\.[0-9]+$' -or
    $version.InternalName -cne 'dorham-native' -or $version.OriginalFilename -cne 'Dorham.exe') {
    throw 'Expected a Dorham 2.5 installed-feature alpha application.'
}

Add-Type -AssemblyName System.Security.Cryptography.ProtectedData
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

// This switch affects only the test EXE. The destination is fixed to the
// disposable harness. There is no request parsing, logging or external route.
public sealed class DorhamUpgradeLink : IDisposable {
    private readonly TcpListener listener = new TcpListener(IPAddress.Loopback, 0);
    private volatile bool closed;
    private int refused;
    public volatile bool Online = true;
    public int Refused => Volatile.Read(ref refused);
    public string Origin => "http://127.0.0.1:" + ((IPEndPoint)listener.LocalEndpoint).Port;
    public DorhamUpgradeLink() {
        listener.Start(16);
        _ = Accept();
    }
    private async Task Accept() {
        while (!closed) {
            TcpClient socket;
            try { socket = await listener.AcceptTcpClientAsync().ConfigureAwait(false); }
            catch { return; }
            if (!Online || closed) {
                socket.Dispose();
                Interlocked.Increment(ref refused);
            } else {
                _ = Forward(socket);
            }
        }
    }
    private async Task Forward(TcpClient client) {
        using (client)
        using (var server = new TcpClient(AddressFamily.InterNetwork)) {
            try {
                await server.ConnectAsync(IPAddress.Loopback, 38473).ConfigureAwait(false);
                var a = client.GetStream();
                var b = server.GetStream();
                var toServer = a.CopyToAsync(b);
                var toClient = b.CopyToAsync(a);
                await Task.WhenAny(toServer, toClient).ConfigureAwait(false);
                client.Close();
                server.Close();
                await Task.WhenAll(toServer, toClient).ConfigureAwait(false);
            } catch (IOException) {
            } catch (SocketException) {
            } catch (ObjectDisposedException) { }
        }
    }
    public void Dispose() {
        closed = true;
        listener.Stop();
    }
}

public static class DorhamUpgradeWindow {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] private struct Memory {
        public uint Size, Load;
        public ulong Total, Available, A, B, C, D, E;
    }
    [DllImport("kernel32.dll")] private static extern bool GlobalMemoryStatusEx(ref Memory m);
    public static double Ram() {
        var m = new Memory { Size = (uint)Marshal.SizeOf<Memory>() };
        if (!GlobalMemoryStatusEx(ref m)) throw new InvalidOperationException();
        return (m.Total - m.Available) / 1073741824.0;
    }
    // A kill-on-close job also covers the harness's independent RAM stop.
    // The script never enumerates or kills processes by name.
    [DllImport("kernel32.dll")] private static extern IntPtr CreateJobObjectW(IntPtr sa, IntPtr name);
    [DllImport("kernel32.dll")] private static extern bool SetInformationJobObject(IntPtr job, int info, byte[] data, uint length);
    [DllImport("kernel32.dll")] public static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr handle);
    public static IntPtr Job() {
        IntPtr job = CreateJobObjectW(IntPtr.Zero, IntPtr.Zero);
        if (job == IntPtr.Zero) throw new InvalidOperationException();
        // x64 JOBOBJECT_EXTENDED_LIMIT_INFORMATION. BasicLimitInformation.LimitFlags
        // is the DWORD after the two LARGE_INTEGER time limits.
        byte[] data = new byte[144];
        BitConverter.GetBytes(0x2000u).CopyTo(data, 16);
        if (!SetInformationJobObject(job, 9, data, (uint)data.Length)) {
            CloseHandle(job);
            throw new InvalidOperationException();
        }
        return job;
    }
    public static bool InstalledMarker(string path) {
        // Debug builds have no stable-release marker. Check the installed
        // edition's UTF-16 mutex instead of trusting the renamed EXE.
        var marker = Encoding.Unicode.GetBytes("Local\\DorhamNative\0");
        var chunk = new byte[65536 + marker.Length];
        using (var file = File.OpenRead(path)) {
            int overlap = 0, count;
            while ((count = file.Read(chunk, overlap, 65536)) > 0) {
                int n = count + overlap;
                if (chunk.AsSpan(0, n).IndexOf(marker.AsSpan()) >= 0) return true;
                overlap = Math.Min(marker.Length - 1, n);
                Buffer.BlockCopy(chunk, n - overlap, chunk, 0, overlap);
            }
        }
        return false;
    }
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr dpi);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr h, StringBuilder text, int length);
    private delegate bool EnumProc(IntPtr h, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc cb, IntPtr data);
    public static IntPtr Find(uint pid) {
        IntPtr result = IntPtr.Zero;
        EnumWindows((h, unused) => {
            uint owner;
            GetWindowThreadProcessId(h, out owner);
            if (owner == pid) {
                var title = new StringBuilder(160);
                GetWindowText(h, title, title.Capacity);
                if (title.ToString() == "Dorham") {
                    result = h;
                    return false;
                }
            }
            return true;
        }, IntPtr.Zero);
        return result;
    }
}
'@

$script:peak = 0.0
$script:child = $null
$script:failure = ''
$script:stage = 'initial checks'
$script:http = $null
$script:link = $null
$script:job = [IntPtr]::Zero
$utf8 = [Text.UTF8Encoding]::new($false, $true)
$server = 'http://127.0.0.1:38473'

function Stop-UpgradeCheck([string]$Reason) {
    $script:failure = $Reason
    throw 'Windows upgrade check failed.'
}
function Assert-UpgradeRam {
    $script:peak = [Math]::Max($script:peak, [DorhamUpgradeWindow]::Ram())
    if ($script:peak -ge 15.5) { Stop-UpgradeCheck 'RAM reached the 15.5 GiB limit.' }
}
function Assert-UpgradeRunning {
    Assert-UpgradeRam
    if (!$script:child -or $script:child.HasExited) { Stop-UpgradeCheck 'The owned candidate exited early.' }
}
function Invoke-UpgradeApi([string]$Route, [object]$Body = $null, [string]$Access = '') {
    Assert-UpgradeRam
    $method = if ($null -eq $Body) { [Net.Http.HttpMethod]::Get } else { [Net.Http.HttpMethod]::Post }
    $request = [Net.Http.HttpRequestMessage]::new($method, "$server/api/v1/$Route")
    $response = $null
    try {
        $request.Headers.Add('X-Dorham-Native', '1')
        if ($Access) { $request.Headers.Authorization = [Net.Http.Headers.AuthenticationHeaderValue]::new('Bearer', $Access) }
        if ($null -ne $Body) {
            if (!$Body.requestId) { $Body.requestId = [guid]::NewGuid().ToString() }
            $json = ConvertTo-Json -InputObject $Body -Depth 20 -Compress
            $request.Content = [Net.Http.StringContent]::new($json, $utf8, 'application/json')
        }
        $response = $script:http.SendAsync($request).GetAwaiter().GetResult()
        if (!$response.IsSuccessStatusCode) {
            Stop-UpgradeCheck "Loopback request failed with HTTP $([int]$response.StatusCode)."
        }
        $json = $response.Content.ReadAsStringAsync().GetAwaiter().GetResult()
        return ConvertFrom-Json -InputObject $json -AsHashtable -Depth 64
    } finally {
        if ($response) { $response.Dispose() }
        $request.Dispose()
    }
}
function Protect-UpgradeText([string]$Text) {
    $plain = $utf8.GetBytes($Text)
    try {
        $encrypted = [Security.Cryptography.ProtectedData]::Protect(
            $plain, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
        return [Convert]::ToBase64String($encrypted)
    } finally { [Array]::Clear($plain, 0, $plain.Length) }
}
function Unprotect-UpgradeText([byte[]]$Bytes) {
    $plain = [Security.Cryptography.ProtectedData]::Unprotect(
        $Bytes, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
    try { return $utf8.GetString($plain) }
    finally { [Array]::Clear($plain, 0, $plain.Length) }
}
function Read-UpgradeBytes([string]$File) {
    # Never hold a deny-delete handle over an atomic GPUI profile replacement.
    $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
    $source = [IO.File]::Open($File,[IO.FileMode]::Open,[IO.FileAccess]::Read,$share)
    $memory = [IO.MemoryStream]::new()
    try {
        $source.CopyTo($memory)
        return ,$memory.ToArray()
    } finally { $source.Dispose(); $memory.Dispose() }
}
function Read-UpgradeDocument([string]$File) {
    $json = Unprotect-UpgradeText (Read-UpgradeBytes $File)
    return ConvertFrom-Json -InputObject $json -AsHashtable -Depth 64
}
function Get-UpgradeCache([string[]]$Parts) {
    # Vault::key appends a NUL after every UTF-8 component, including the last.
    $bytes = $utf8.GetBytes(($Parts -join [char]0) + [char]0)
    $hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
    return Join-Path $native "$hash.dpapi"
}

function Write-TauriFixture([string]$Secret) {
    if ($script:child) { Stop-UpgradeCheck 'A write was attempted while GPUI was running.' }
    # Tauri serializes its own Settings struct. In particular it drops unknown
    # GPUI fields, so a stale gpuiSession cannot make re-upgrade appear to work.
    $settings = [ordered]@{
        server = $origin
        secret = Protect-UpgradeText $Secret
        voiceOverlay = @{
            enabled = $false
            position = 'top-right'
            opacity = 75
            speakersOnly = $true
            monitor = $null
            layout = 'pills'
            avatarShape = 'rounded-square'
            scale = 110
        }
        downloadFolder = $null
        windowPlacement = @{ normal_bounds = @(70, 65, 1350, 865); maximized = $false }
        migrated = $true
    }
    $json = ConvertTo-Json -InputObject $settings -Depth 12 -Compress
    [IO.File]::WriteAllText($settingsFile, $json, $utf8)
    if ((Unprotect-UpgradeText ([Convert]::FromBase64String($settings.secret))) -cne $Secret) {
        Stop-UpgradeCheck 'Synthetic Tauri DPAPI round trip failed.'
    }
}
function Read-UpgradeSession {
    $text = $utf8.GetString((Read-UpgradeBytes $settingsFile))
    $saved = ConvertFrom-Json -InputObject $text -AsHashtable
    if ($saved.server -cne $origin -or !$saved.migrated -or $saved.voiceOverlay.layout -cne 'pills' -or
        $saved.voiceOverlay.scale -ne 110 -or $saved.windowPlacement.normal_bounds[2] -ne 1350) {
        Stop-UpgradeCheck 'The Tauri server or unrelated preferences changed.'
    }
    if (!$saved.secret) { Stop-UpgradeCheck 'Saved device credential was cleared.' }
    if (!$saved.gpuiSession) { return $null }
    $token = Unprotect-UpgradeText ([Convert]::FromBase64String($saved.secret))
    $record = Unprotect-UpgradeText ([Convert]::FromBase64String($saved.gpuiSession))
    $session = ConvertFrom-Json -InputObject $record -AsHashtable
    if ($session.rotation -or !$session.account) { return $null }
    if ($session.revoked -or $session.account -cne $account -or $session.username -cne $username -or
        $session.origin -cne $origin -or $session.access.Length -lt 20 -or $session.refresh.Length -lt 20 -or
        $session.refresh -cne $token -or $session.issued -le 0) {
        Stop-UpgradeCheck 'The protected native and Tauri records disagree.'
    }
    foreach ($sensitive in @($session.access, $token, $initial.refreshToken, $env:DORHAM_FIXTURE_PASSWORD)) {
        if ($text.Contains($sensitive)) { Stop-UpgradeCheck 'Plaintext credentials appeared in settings.' }
    }
    # Emulated Tauri rollback below must use its own legacy field.
    $session['legacyToken'] = $token
    return $session
}
function Invoke-TauriRenewal([string]$Old, [switch]$Interrupt) {
    $proof = [Convert]::ToBase64String([Security.Cryptography.RandomNumberGenerator]::GetBytes(32)).TrimEnd('=').Replace('+','-').Replace('/','_')
    $requestId = [guid]::NewGuid().ToString()
    $pending = @{token=$Old; rotation=@{id=$requestId; proof=$proof}}
    Write-TauriFixture (ConvertTo-Json -InputObject $pending -Depth 6 -Compress)
    $data = Invoke-UpgradeApi 'auth/refresh-safe' @{requestId=$requestId; refreshToken=$Old; retryProof=$proof}
    if ($data.refreshToken.Length -lt 20 -or $data.refreshToken -ceq $Old -or $data.accessToken.Length -lt 20) {
        Stop-UpgradeCheck 'The server did not rotate the Tauri-compatible session.'
    }
    $identity = Invoke-UpgradeApi 'auth/me' $null $data.accessToken
    if ($identity.user.id -cne $account) { Stop-UpgradeCheck 'Simulated rollback resumed the wrong account.' }
    if (!$Interrupt) { Write-TauriFixture $data.refreshToken }
    return $data
}
function Start-UpgradeCandidate {
    Assert-UpgradeRam
    $existing = $null
    if ([Threading.Mutex]::TryOpenExisting('Local\DorhamNative', [ref]$existing)) {
        $existing.Dispose()
        Stop-UpgradeCheck 'Another installed GPUI instance is running. It was left alone.'
    }
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $binary.FullName
    $info.WorkingDirectory = $sandbox
    $info.UseShellExecute = $false
    $info.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $info.CreateNoWindow = $true
    # No inherited password, user locations, fixture hooks, service keys or
    # proxy environment. The EXE gets only the synthetic Tauri settings file.
    $info.Environment.Clear()
    foreach ($name in @('SystemRoot','WINDIR','SystemDrive','COMSPEC','PATHEXT','PROCESSOR_ARCHITECTURE','NUMBER_OF_PROCESSORS')) {
        $value = [Environment]::GetEnvironmentVariable($name)
        if ($value) { $info.Environment[$name] = $value }
    }
    $info.Environment['PATH'] = "$runtime;$env:SystemRoot\System32;$env:SystemRoot"
    $info.Environment['TEMP'] = $temp
    $info.Environment['TMP'] = $temp
    $info.Environment['USERPROFILE'] = $sandbox
    $info.Environment['HOME'] = $sandbox
    $info.Environment['LOCALAPPDATA'] = $localData
    $info.Environment['APPDATA'] = $roaming
    $info.Environment['NO_PROXY'] = '127.0.0.1,localhost'
    $script:child = [Diagnostics.Process]::Start($info)
    if (![DorhamUpgradeWindow]::AssignProcessToJobObject($script:job, $script:child.Handle)) {
        Stop-UpgradeCheck 'Could not bind the test process to the disposable job.'
    }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($clock.Elapsed.TotalSeconds -lt 15) {
        Assert-UpgradeRunning
        $handle = [DorhamUpgradeWindow]::Find($script:child.Id)
        if ($handle -ne [IntPtr]::Zero) {
            [void][DorhamUpgradeWindow]::ShowWindowAsync($handle,4)
            return
        }
        Start-Sleep -Milliseconds 90
    }
    Stop-UpgradeCheck 'No owned installed-edition window appeared.'
}
function Close-UpgradeCandidate {
    Assert-UpgradeRunning
    $handle = [DorhamUpgradeWindow]::Find($script:child.Id)
    if ($handle -eq [IntPtr]::Zero -or ![DorhamUpgradeWindow]::PostMessageW(
        $handle,0x10,[IntPtr]::Zero,[IntPtr]::Zero)) {
        Stop-UpgradeCheck 'Could not request an orderly exit from the owned window.'
    }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (!$script:child.WaitForExit(90)) {
        Assert-UpgradeRam
        if ($clock.Elapsed.TotalSeconds -ge 10) { Stop-UpgradeCheck 'The candidate did not exit after WM_CLOSE.' }
    }
    if ($script:child.ExitCode -ne 0) { Stop-UpgradeCheck 'The candidate reported an unsuccessful shutdown.' }
    $script:child.Dispose()
    $script:child = $null
    if (![IO.File]::Exists($accountFile) -or (Read-UpgradeDocument $accountFile).room -cne $room) {
        Stop-UpgradeCheck 'Shutdown did not persist the expected encrypted current room.'
    }
}
function Save-UpgradeEvidence([string]$Label) {
    # Never capture the desktop, a different process or an arbitrary window.
    for ($i=0; $i -lt 6; $i++) {
        Assert-UpgradeRunning
        Start-Sleep -Milliseconds 100
    }
    $handle = [DorhamUpgradeWindow]::Find($script:child.Id)
    if ($handle -eq [IntPtr]::Zero) { Stop-UpgradeCheck 'Lost the test window.' }
    $bounds = [DorhamUpgradeWindow+Rect]::new()
    if (![DorhamUpgradeWindow]::GetWindowRect($handle,[ref]$bounds)) { return }
    $width = $bounds.Right - $bounds.Left
    $height = $bounds.Bottom - $bounds.Top
    if ($width -lt 320 -or $height -lt 240 -or $width -gt 3000 -or $height -gt 1900) { return }
    $image = [Drawing.Bitmap]::new($width,$height)
    $graphics = $null
    try {
        $graphics = [Drawing.Graphics]::FromImage($image)
        $dc = $graphics.GetHdc()
        try {
            if ([DorhamUpgradeWindow]::Find($script:child.Id) -ne $handle) { return }
            if (![DorhamUpgradeWindow]::PrintWindow($handle,$dc,2)) { return }
        } finally { $graphics.ReleaseHdc($dc) }
        $colors = [Collections.Generic.HashSet[int]]::new()
        for ($y=65; $y -lt $height-20; $y+=17) {
            for ($x=24; $x -lt $width-20; $x+=17) {
                [void]$colors.Add($image.GetPixel($x,$y).ToArgb())
            }
        }
        if ($colors.Count -lt 8) { return }
        $proof = Join-Path $artifacts "upgrade-$Label.png"
        if ([IO.File]::Exists($proof) -and ((Get-Item -LiteralPath $proof).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            Stop-UpgradeCheck 'Unexpected proof path.'
        }
        $image.Save($proof,[Drawing.Imaging.ImageFormat]::Png)
        Write-Host "Captured owned candidate window at artifacts/v250/upgrade-$Label.png"
    } finally {
        if ($graphics) { $graphics.Dispose() }
        $image.Dispose()
    }
}

function Invoke-OnlineUpgrade([string]$Label, [string]$ExpectedText, [string]$Previous) {
    $script:stage = "$Label startup"
    $script:link.Online = $true
    Start-UpgradeCandidate
    $script:stage = "$Label session and history restore"
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $session = $null
    while ($clock.Elapsed.TotalSeconds -lt 24) {
        Assert-UpgradeRunning
        if ([IO.File]::Exists($snapshotFile) -and [IO.File]::Exists($historyFile)) {
            $history = Read-UpgradeDocument $historyFile
            if ($history.messages.content -ccontains $ExpectedText) {
                $session = Read-UpgradeSession
                if ($session) { break }
            }
        }
        Start-Sleep -Milliseconds 110
    }
    if (!$session -or $session.refresh -ceq $Previous) {
        Stop-UpgradeCheck 'The candidate did not rotate the previous token and load fresh history.'
    }
    $snapshot = Read-UpgradeDocument $snapshotFile
    if ($snapshot.me.id -cne $account -or $snapshot.channels.conversationId -cnotcontains $room) {
        Stop-UpgradeCheck 'Unexpected encrypted snapshot identity or room.'
    }
    if ($Label -eq 'online') { Save-UpgradeEvidence $Label }
    $script:stage = "$Label clean shutdown"
    Close-UpgradeCandidate
    $persisted = Read-UpgradeSession
    if ($persisted.refresh -cne $session.refresh -or $persisted.access -cne $session.access) {
        Stop-UpgradeCheck 'Session was lost on shutdown.'
    }
    $identity = Invoke-UpgradeApi 'auth/me' $null $persisted.access
    if ($identity.user.id -cne $account) { Stop-UpgradeCheck 'Persisted access belongs to another account.' }
    return $persisted
}

$exitCode = 1
try {
    Assert-UpgradeRam
    if (![DorhamUpgradeWindow]::InstalledMarker($binary.FullName)) {
        Stop-UpgradeCheck 'The EXE lacks the installed-edition mutex. Refusing a portable or loopback build.'
    }
    [void][DorhamUpgradeWindow]::SetThreadDpiAwarenessContext([IntPtr](-4))
    $script:job = [DorhamUpgradeWindow]::Job()
    $script:stage = 'local fixture setup'
    $sandbox = Join-Path $base ('upgrade-' + [guid]::NewGuid().ToString('N'))
    if (Test-Path -LiteralPath $sandbox) { Stop-UpgradeCheck 'Expected a fresh sandbox.' }
    $localData = Join-Path $sandbox 'AppData\Local'
    $roaming = Join-Path $sandbox 'AppData\Roaming'
    $temp = Join-Path $localData 'Temp'
    $device = Join-Path $localData 'com.dorham.chat'
    $native = Join-Path $device 'native'
    $settingsFile = Join-Path $device 'settings.json'
    foreach ($path in @($temp, $device, $roaming)) { [void][IO.Directory]::CreateDirectory($path) }

    $handler = [Net.Http.HttpClientHandler]::new()
    $handler.AllowAutoRedirect = $false
    $handler.UseProxy = $false
    $handler.UseCookies = $false
    $script:http = [Net.Http.HttpClient]::new($handler)
    $script:http.Timeout = [TimeSpan]::FromSeconds(10)
    if ((Invoke-UpgradeApi 'config').publicUrl -cne $server) {
        Stop-UpgradeCheck 'Unexpected fixture origin.'
    }
    $script:link = [DorhamUpgradeLink]::new()
    $origin = $script:link.Origin
    $script:stage = 'synthetic native registration'
    $username = 'upgrade_' + [guid]::NewGuid().ToString('N').Substring(0,14)
    $initial = Invoke-UpgradeApi 'auth/register' @{
        username = $username
        displayName = 'Windows QA'
        language = 'en-US'
        password = $env:DORHAM_FIXTURE_PASSWORD
    }
    $account = $initial.user.id
    if (!$account -or $initial.accessToken.Length -lt 20 -or $initial.refreshToken.Length -lt 20) {
        Stop-UpgradeCheck 'Missing native registration credentials.'
    }
    $script:stage = 'synthetic text room'
    $space = Invoke-UpgradeApi 'servers' @{name='Migration lab'} $initial.accessToken
    $bootstrap = Invoke-UpgradeApi 'bootstrap' $null $initial.accessToken
    $first = $bootstrap.channels | Where-Object {
        $_.serverId -ceq $space.id -and $_.conversationId -and $_.permissions.view -ne $false
    } | Select-Object -First 1
    $room = $first.conversationId
    if (!$room -or $first.kind -cne 'text') { Stop-UpgradeCheck 'Expected a new default text room.' }
    $snapshotFile = Get-UpgradeCache @('snapshot', $origin, $account)
    $historyFile = Get-UpgradeCache @('chat', $origin, $account, $room)
    $accountFile = Get-UpgradeCache @('account', $origin, $account)
    $firstText = 'Saved before the Windows upgrade'
    $secondText = 'Synced after returning to the earlier format'
    $thirdText = 'Recovered the interrupted renewal'
    [void](Invoke-UpgradeApi 'messages' @{conversationId=$room; content=$firstText} $initial.accessToken)
    Write-TauriFixture $initial.refreshToken
    $one = Invoke-OnlineUpgrade 'online' $firstText $initial.refreshToken
    Write-Host 'PASS installed-feature EXE restored Tauri DPAPI, rotated the token and saved the correct room.'

    $script:stage = 'offline restart'
    $savedBefore = (Get-FileHash -LiteralPath $settingsFile -Algorithm SHA256).Hash
    $roomBefore = (Get-FileHash -LiteralPath $accountFile -Algorithm SHA256).Hash
    $script:link.Online = $false
    $before = $script:link.Refused
    Start-UpgradeCandidate
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($clock.Elapsed.TotalSeconds -lt 8) {
        Assert-UpgradeRunning
        if ($script:link.Refused -gt $before -and $clock.Elapsed.TotalSeconds -gt 2.5) { break }
        Start-Sleep -Milliseconds 95
    }
    if ($script:link.Refused -le $before) { Stop-UpgradeCheck 'The candidate did not encounter the simulated outage.' }
    Save-UpgradeEvidence 'offline'
    Close-UpgradeCandidate
    # Fresh DPAPI output for the account on WM_CLOSE proves the app restored
    # its identity and active room even without any successful connection.
    if ((Get-FileHash -LiteralPath $accountFile -Algorithm SHA256).Hash -ceq $roomBefore -or
        (Get-FileHash -LiteralPath $settingsFile -Algorithm SHA256).Hash -cne $savedBefore -or
        (Read-UpgradeSession).legacyToken -cne $one.legacyToken -or
        (Read-UpgradeDocument $historyFile).messages.content -cnotcontains $firstText) {
        Stop-UpgradeCheck 'Offline restart did not preserve the credential, restored room and history.'
    }
    Write-Host 'PASS outage blocked only the candidate. A cold offline launch restored the account and room without changing credentials.'

    $script:stage = 'simulated Tauri rollback'
    $rolled = Invoke-TauriRenewal $one.legacyToken
    [void](Invoke-UpgradeApi 'messages' @{conversationId=$room;content=$secondText} $rolled.accessToken)
    $two = Invoke-OnlineUpgrade 'return' $secondText $rolled.refreshToken
    Write-Host 'PASS simulated rollback renewed the legacy field. The next GPUI launch accepted the newly written Tauri-only profile.'

    $script:stage = 'lost Tauri renewal response'
    $lost = Invoke-TauriRenewal $two.legacyToken -Interrupt
    [void](Invoke-UpgradeApi 'messages' @{conversationId=$room;content=$thirdText} $lost.accessToken)
    $three = Invoke-OnlineUpgrade 'interrupted' $thirdText $two.legacyToken
    if ($three.refresh -cne $lost.refreshToken -or $three.access -cne $lost.accessToken) {
        Stop-UpgradeCheck 'Interrupted rotation did not recover the exact current token pair.'
    }
    Write-Host 'PASS a pending Tauri proof recovered the same server rotation after the simulated lost response.'
    Write-Host ('Four real GPUI launches. No installer or Tauri process. Peak RAM {0:F2} GiB.' -f $script:peak)
    $exitCode = 0
} catch {
    # Never print tokens, the registration response, proof material or the
    # contents of a settings document, including on malformed fixture input.
    $detail = if ($script:failure) { $script:failure } else { $_.Exception.GetType().Name }
    [Console]::Error.WriteLine("Upgrade check stopped during $script:stage at line $($_.InvocationInfo.ScriptLineNumber). $detail")
} finally {
    if ($script:child) {
        try {
            if (!$script:child.HasExited) { $script:child.Kill(); [void]$script:child.WaitForExit(3000) }
        } finally { $script:child.Dispose() }
    }
    if ($script:job -ne [IntPtr]::Zero) { [void][DorhamUpgradeWindow]::CloseHandle($script:job) }
    if ($script:link) { $script:link.Dispose() }
    if ($script:http) { $script:http.Dispose() }
    # verify.mjs removes only its own disposable root after the server exits.
}
exit $exitCode
