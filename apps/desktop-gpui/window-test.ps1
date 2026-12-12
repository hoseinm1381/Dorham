$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public class PreviewCheck{
 [DllImport("user32.dll")]public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr dpi);
 [DllImport("user32.dll")]public static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int width,int height,uint flags);
 public static IntPtr FindPreview(){return FindWindow(null,"Dorham 2.5 Fixture");}
 public delegate bool EnumProc(IntPtr hwnd,IntPtr l);
 [DllImport("user32.dll")]public static extern bool EnumWindows(EnumProc cb,IntPtr l);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern int GetWindowText(IntPtr hwnd,System.Text.StringBuilder buf,int max);
 public static void Dump(uint id){EnumWindows((h,l)=>{uint p;GetWindowThreadProcessId(h,out p);if(p==id){var b=new System.Text.StringBuilder(300);GetWindowText(h,b,300);Rect r;GetWindowRect(h,out r);Console.WriteLine("preview {0} {1} {2}x{3}",h,b,r.r-r.l,r.b-r.t);}return true;},IntPtr.Zero);}
 [DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string cls,string title);
 [DllImport("user32.dll")]public static extern uint GetWindowThreadProcessId(IntPtr hwnd,out uint pid);
 [DllImport("user32.dll")]public static extern bool ShowWindowAsync(IntPtr hwnd,int cmd);
 [DllImport("user32.dll")]public static extern bool PrintWindow(IntPtr hwnd,IntPtr dc,uint flags);
 [DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr hwnd,out Rect r);
 [StructLayout(LayoutKind.Sequential)]public struct Rect{public int l,t,r,b;}
 [DllImport("kernel32.dll")]public static extern bool GlobalMemoryStatusEx(ref Mem m);
 [StructLayout(LayoutKind.Sequential)]public struct Mem{public uint len,load;public ulong total,avail,a,b,c,d,e;}
 public static double Ram(){Mem m=new Mem();m.len=(uint)Marshal.SizeOf(m);GlobalMemoryStatusEx(ref m);return (m.total-m.avail)/1073741824.0;}
}
'@
$exe=(Resolve-Path artifacts/gpui-target/x86_64-pc-windows-msvc/debug/dorham-native.exe).Path
$peak=[PreviewCheck]::Ram()
if($peak -ge 15.5){throw 'RAM stop'}
if(Get-Process dorham-native -ErrorAction SilentlyContinue){throw 'Preview already running'}
$p=Start-Process -FilePath $exe -WindowStyle Hidden -PassThru -RedirectStandardError "$pwd/artifacts/gpui-smoke.err"
try{
 for($i=0;$i -lt $(if($env:DORHAM_CAPTURE_PID){128}elseif($env:DORHAM_FIXTURE_CALL){65}else{36});$i++){
 Start-Sleep -Milliseconds 100
 $peak=[Math]::Max($peak,[PreviewCheck]::Ram())
 if($peak -ge 15.5){throw 'RAM stop'}
 $p.Refresh()
 if($p.HasExited){Get-Content artifacts/gpui-smoke.err -Tail 12;throw "Preview exited $($p.ExitCode)"}
 }
 $h=$p.MainWindowHandle
 [void][PreviewCheck]::SetThreadDpiAwarenessContext([IntPtr](-4))
 [PreviewCheck]::Dump($p.Id)
 if($h -eq [IntPtr]::Zero){
 $h=[PreviewCheck]::FindPreview()
 $owner=[uint32]0
 [void][PreviewCheck]::GetWindowThreadProcessId($h,[ref]$owner)
 if($owner -ne $p.Id){throw "No matching preview window. Found $owner"}
 [void][PreviewCheck]::ShowWindowAsync($h,4)
 Start-Sleep -Milliseconds 750
 $p.Refresh()
 }
 $p | Select-Object MainWindowHandle,MainWindowTitle,Responding,WS
 foreach($width in @(1590,984)){
 [void][PreviewCheck]::SetWindowPos($h,[IntPtr]::Zero,0,0,$width,650+($width-984)*0.45,22)
 Start-Sleep -Milliseconds 500
 if($h -eq [IntPtr]::Zero){throw 'Missing window handle'}
 $rect=New-Object PreviewCheck+Rect
 [void][PreviewCheck]::GetWindowRect($h,[ref]$rect)
 $rect | Format-List
 $bmp=[System.Drawing.Bitmap]::new(($rect.r-$rect.l),($rect.b-$rect.t))
 $g=[System.Drawing.Graphics]::FromImage($bmp)
 $dc=$g.GetHdc()
 $printed=[PreviewCheck]::PrintWindow($h,$dc,2)
 $g.ReleaseHdc($dc)
 $scenario=if($env:DORHAM_FIXTURE_OFFLINE){"offline-"}elseif($env:DORHAM_FIXTURE_REPLAY){"replay-"}elseif($env:DORHAM_CAPTURE_PID){"capture-"}elseif($env:DORHAM_FIXTURE_CALL){"call-"}else{""}
 $bmp.Save("$pwd/artifacts/gpui-$scenario$width.png",[System.Drawing.Imaging.ImageFormat]::Png)
 $bmp.Save("$pwd/artifacts/gpui-smoke.png",[System.Drawing.Imaging.ImageFormat]::Png)
 $g.Dispose();$bmp.Dispose()
 }
 $p | Select-Object MainWindowTitle,Responding,WorkingSet64,PrivateMemorySize64
 $second=Start-Process -FilePath $exe -WindowStyle Hidden -PassThru
 for($i=0;$i -lt 30 -and !$second.HasExited;$i++){
 Start-Sleep -Milliseconds 100
 if([PreviewCheck]::Ram() -ge 15.5){throw 'RAM stop'}
 }
 if(!$second.HasExited -or $second.ExitCode -ne 0 -or $p.HasExited){throw 'Second launch failed'}
 Write-Output "Single instance OK. Capture $printed. Peak RAM $peak GiB"
}finally{
 if($second -and !$second.HasExited){$second.Kill()}
 if(!$p.HasExited){[void]$p.CloseMainWindow();if(!$p.WaitForExit(2000)){$p.Kill()}}
}
