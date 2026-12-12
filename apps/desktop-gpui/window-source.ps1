# Two synthetic windows owned by the local fixture. No desktop or other apps.
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
Add-Type -TypeDefinition 'using System;using System.Runtime.InteropServices;public class DorhamCaptureFixture{[DllImport("user32.dll")]public static extern bool ShowWindow(IntPtr window,int command);}'
$windows=@()
foreach ($n in 0,1) {
    $form=[Windows.Forms.Form]::new()
    $form.Text="Dorham QA $($env:DORHAM_CAPTURE_NAME) $n"
    $form.ClientSize=[Drawing.Size]::new(864,486)
    $form.StartPosition='Manual'
    $form.Location=[Drawing.Point]::new((250+$n*40),(210+$n*40))
    $form.BackColor=[Drawing.ColorTranslator]::FromHtml(@('#3c3dad','#09664d')[$n])
    $form.Tag=$n
    $form.Add_Paint({
       param($sender,$event)
       $brush=[Drawing.Brushes]::White
       $font=[Drawing.Font]::new('Segoe UI',33,[Drawing.FontStyle]::Bold)
       $event.Graphics.DrawString("Dorham   /   $($sender.Tag + 1)",$font,$brush,60,55)
       $font.Dispose()
       $event.Graphics.FillRectangle($brush,65,194,714,10)
       $event.Graphics.FillEllipse($brush,65+([int64]([Environment]::TickCount64/5)%550),264,80,80)
    })
    $form.Show()
    [void][DorhamCaptureFixture]::ShowWindow($form.Handle,4)
    $windows+=$form
}
$timer=[Windows.Forms.Timer]::new()
$timer.Interval=50
$since=[System.Diagnostics.Stopwatch]::StartNew()
$timer.Add_Tick({
    if ($since.Elapsed.TotalSeconds -gt 50 -or !(Get-Process -Id $env:DORHAM_TEST_OWNER -ErrorAction SilentlyContinue)) {
        [Windows.Forms.Application]::Exit()
    }
    foreach ($form in $windows) { $form.Invalidate() }
})
$timer.Start()
try { [Windows.Forms.Application]::Run() } finally { $timer.Dispose(); foreach ($form in $windows) { $form.Dispose() } }
