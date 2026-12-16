using System;
using System.Diagnostics;
using System.Drawing;
using System.Windows.Forms;
static class TransitionCaptureTest {
 [STAThread] static void Main() {
  var form=new Form {Text="Nexus Echo - Fuente transicion",ClientSize=new Size(640,360),StartPosition=FormStartPosition.CenterScreen};
  var label=new Label {Dock=DockStyle.Fill,TextAlign=ContentAlignment.MiddleCenter,Font=new Font("Segoe UI",24)}; form.Controls.Add(label);
  var clock=Stopwatch.StartNew(); var timer=new Timer {Interval=67};
  timer.Tick+=(s,e)=>{ if(clock.Elapsed.TotalSeconds>=8){timer.Stop();label.Text="Ventana estatica";return;} label.Text="Movimiento " + clock.Elapsed.TotalSeconds.ToString("0.00"); };
  form.Shown+=(s,e)=>timer.Start(); form.FormClosed+=(s,e)=>timer.Dispose(); Application.Run(form);
 }
}



