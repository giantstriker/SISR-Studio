using System.Diagnostics;
using Microsoft.Win32;

namespace SisrUninstall;

internal static class Program
{
    [STAThread]
    static void Main()
    {
        ApplicationConfiguration.Initialize();
        Application.Run(new UninstallForm());
    }
}

internal sealed class UninstallForm : Form
{
    private readonly CheckBox _removeDrivers;
    private readonly ProgressBar _progress;
    private readonly Label _status;
    private readonly Button _uninstallBtn;
    private readonly string _appDir;

    public UninstallForm()
    {
        _appDir = AppContext.BaseDirectory.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        Text = "卸载 SISR Studio";
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        StartPosition = FormStartPosition.CenterScreen;
        ClientSize = new Size(480, 225);
        Font = new Font("Microsoft YaHei UI", 9.5f);

        var title = new Label
        {
            Text = "卸载 SISR Studio",
            Font = new Font("Microsoft YaHei UI", 12f, FontStyle.Bold),
            Location = new Point(20, 16),
            AutoSize = true
        };
        var pathLabel = new Label
        {
            Text = $"目标目录：{_appDir}",
            ForeColor = Color.DimGray,
            Location = new Point(20, 48),
            Width = 440,
            AutoEllipsis = true
        };
        var note = new Label
        {
            Text = "将自动恢复实体手柄原生驱动、关闭相关进程，并彻底删除快捷方式与本目录所有文件。",
            Location = new Point(20, 74),
            Width = 440,
            Height = 36
        };
        _removeDrivers = new CheckBox
        {
            Text = "同时卸载 HidHide 与 USB/IP 系统驱动并清理驱动配置数据",
            Checked = false,
            Location = new Point(20, 114),
            AutoSize = true
        };
        _progress = new ProgressBar
        {
            Location = new Point(20, 146),
            Width = 440,
            Height = 18
        };
        _status = new Label
        {
            Text = "准备就绪",
            Location = new Point(20, 174),
            Width = 310
        };
        _uninstallBtn = new Button
        {
            Text = "确认卸载",
            Location = new Point(358, 174),
            Width = 102,
            Height = 32
        };
        _uninstallBtn.Click += async (_, _) => await RunUninstallAsync();

        Controls.AddRange(new Control[] { title, pathLabel, note, _removeDrivers, _progress, _status, _uninstallBtn });
    }

    private void SetStatus(string text, int pct)
    {
        if (InvokeRequired) { Invoke(() => SetStatus(text, pct)); return; }
        _status.Text = text;
        _progress.Value = Math.Clamp(pct, 0, 100);
    }

    private async Task RunUninstallAsync()
    {
        var ans = MessageBox.Show(
            this,
            $"确定要彻底卸载并删除目录吗？\n{_appDir}",
            "确认卸载 SISR Studio",
            MessageBoxButtons.YesNo,
            MessageBoxIcon.Warning);
        if (ans != DialogResult.Yes) return;

        _uninstallBtn.Enabled = false;
        _removeDrivers.Enabled = false;
        bool removeDrivers = _removeDrivers.Checked;

        await Task.Run(() =>
        {
            SetStatus("正在关闭 SISR Studio 及相关进程...", 15);
            foreach (var name in new[] { "SISR Studio", "sisr-studio", "GIH.Mapped", "GIH.Switch" })
            {
                foreach (var p in Process.GetProcessesByName(name))
                {
                    try
                    {
                        if (!p.HasExited)
                        {
                            p.CloseMainWindow();
                            if (!p.WaitForExit(1500)) { p.Kill(true); p.WaitForExit(2000); }
                        }
                    }
                    catch { }
                }
            }

            SetStatus("正在恢复实体手柄原生驱动...", 35);
            string switcher = Path.Combine(_appDir, "GIH.Switch.exe");
            if (File.Exists(switcher))
            {
                RunProcess(switcher, "--restore");
            }

            if (removeDrivers)
            {
                SetStatus("正在卸载 HidHide 与 USB/IP 驱动...", 55);
                foreach (var code in FindHidHideProductCodes())
                    RunProcess("msiexec.exe", $"/x {code} /qn /norestart");
                string usbipUninst = @"C:\Program Files\USBip\unins000.exe";
                if (File.Exists(usbipUninst))
                    RunProcess(usbipUninst, "/VERYSILENT /NORESTART");
                foreach (var d in new[]
                {
                    Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData), "Nefarius Software Solutions e.U.", "HidHide"),
                    Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Nefarius Software Solutions e.U.", "HidHide"),
                    Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Nefarius Software Solutions e.U.", "HidHide"),
                })
                {
                    try { if (Directory.Exists(d)) Directory.Delete(d, true); } catch { }
                }
            }

            SetStatus("正在清理快捷方式、注册表与残留日志...", 80);
            try { File.Delete(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), "SISR Studio.lnk")); } catch { }
            try
            {
                string startDir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonPrograms), "SISR Studio");
                if (Directory.Exists(startDir)) Directory.Delete(startDir, true);
            }
            catch { }
            try
            {
                string oldGih = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "GIH");
                if (Directory.Exists(oldGih)) Directory.Delete(oldGih, true);
            }
            catch { }
            try
            {
                Registry.LocalMachine.DeleteSubKeyTree(@"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\SISRStudio", false);
            }
            catch { }

            SetStatus("正在移除安装目录...", 95);
        });

        MessageBox.Show(
            this,
            removeDrivers
                ? "SISR Studio 及相关驱动已卸载完成。若卸载了内核驱动，建议重启一次电脑以彻底释放驱动文件。"
                : "SISR Studio 已彻底卸载完成。",
            "卸载完成",
            MessageBoxButtons.OK,
            MessageBoxIcon.Information);

        // Self-delete the entire application directory after this process exits.
        string safeDir = _appDir.Replace("\"", "");
        Process.Start(new ProcessStartInfo("cmd.exe", $"/c timeout /t 2 /nobreak >nul & rd /s /q \"{safeDir}\"")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            WorkingDirectory = Path.GetTempPath()
        });
        Close();
    }

    private static List<string> FindHidHideProductCodes()
    {
        var codes = new List<string>();
        foreach (var rootPath in new[]
        {
            @"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            @"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"
        })
        {
            using var root = Registry.LocalMachine.OpenSubKey(rootPath);
            if (root == null) continue;
            foreach (var subName in root.GetSubKeyNames())
            {
                using var sub = root.OpenSubKey(subName);
                var name = sub?.GetValue("DisplayName") as string;
                if (name != null && name.Contains("HidHide", StringComparison.OrdinalIgnoreCase)
                    && subName.StartsWith("{") && subName.EndsWith("}"))
                    codes.Add(subName);
            }
        }
        return codes;
    }

    private static void RunProcess(string file, string args)
    {
        try
        {
            using var p = Process.Start(new ProcessStartInfo(file, args)
            {
                UseShellExecute = false,
                CreateNoWindow = true
            });
            p?.WaitForExit(30000);
        }
        catch { }
    }
}
