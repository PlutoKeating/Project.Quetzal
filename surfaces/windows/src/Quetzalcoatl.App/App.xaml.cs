using System.Diagnostics;

namespace Quetzalcoatl.App;

using Microsoft.UI.Xaml;

/// <summary>应用入口：普通启动只打开一个说明窗口；Velopack 钩子则转给 qz.exe，不打开窗口。</summary>
public partial class App : Application
{
    private static readonly string[] VelopackHookFlags =
    [
        "--veloapp-install",
        "--veloapp-uninstall",
        "--veloapp-updated",
        "--veloapp-obsolete",
    ];

    private MainWindow? _window;

    public App()
    {
        InitializeComponent();
    }

    /// <inheritdoc />
    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        _ = args;
        if (TryRunVelopackHook(out var exitCode))
        {
            Environment.Exit(exitCode);
            return;
        }
        _window = new MainWindow();
        _window.Activate();
    }

    /// <summary>
    /// Velopack 会以主程序执行安装/卸载钩子。外壳把全部参数原样交给同目录的 qz.exe，
    /// 由它登记安装、自启任务、宿主接入与卸载清理；钩子模式下不打开窗口。
    /// </summary>
    private static bool TryRunVelopackHook(out int exitCode)
    {
        exitCode = 0;
        var commandLine = Environment.GetCommandLineArgs();
        var hasHook = false;
        foreach (var arg in commandLine)
        {
            if (Array.IndexOf(VelopackHookFlags, arg) >= 0)
            {
                hasHook = true;
                break;
            }
        }
        if (!hasHook)
        {
            return false;
        }

        var qz = Path.Combine(AppContext.BaseDirectory, "qz.exe");
        if (!File.Exists(qz))
        {
            exitCode = 1;
            return true;
        }

        var startInfo = new ProcessStartInfo(qz)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        for (var index = 1; index < commandLine.Length; index++)
        {
            startInfo.ArgumentList.Add(commandLine[index]);
        }

        using var process = Process.Start(startInfo);
        if (process is null)
        {
            exitCode = 1;
            return true;
        }
        process.WaitForExit();
        exitCode = process.ExitCode;
        return true;
    }
}
