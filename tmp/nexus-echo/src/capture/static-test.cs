using System;
using System.Drawing;
using System.Windows.Forms;
static class StaticCaptureTest {
 [STAThread] static void Main(string[] args) {
  var form = new Form { Text = "Nexus Echo - Fuente estatica", FormBorderStyle = FormBorderStyle.None, ClientSize = new Size(640,360), StartPosition = FormStartPosition.CenterScreen, BackColor = Color.Navy };
  var label = new Label { Dock = DockStyle.Fill, Text = "Prueba estatica", TextAlign = ContentAlignment.MiddleCenter, ForeColor = Color.White, Font = new Font("Segoe UI", 26) };
  form.Controls.Add(label);
  if (args.Length > 0 && (args[0] == "resize" || args[0] == "close")) {
   var timer = new Timer { Interval = 3500 };
   timer.Tick += (s, e) => { timer.Stop(); if (args[0] == "resize") form.ClientSize = new Size(800, 450); else form.Close(); };
   form.Shown += (s, e) => timer.Start();
   form.FormClosed += (s, e) => timer.Dispose();
  }
  Application.Run(form);
 }
}

