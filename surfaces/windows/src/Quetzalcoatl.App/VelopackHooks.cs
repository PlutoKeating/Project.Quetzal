using System.ComponentModel;
using System.Diagnostics;

namespace Quetzalcoatl.App;

/// <summary>
/// Velopack 在安装/卸载/更新时直接调用主程序的 --veloapp-* 钩子；这里在 Main 最前面
/// 把全部参数交给同目录 qz.exe，等待有界时间并传播退出码，全程不创建窗口。
/// </summary>
internal static class VelopackHooks
{
    private static readonly string[] HookFlags =
    [
        "--veloapp-install",
        "--veloapp-uninstall",
        "--veloapp-updated",
        "--veloapp-obsolete",
    ];

    private const int HookTimeoutMs = 25_000;
    private const int OutputDrainMs = 2_000;

    public static bool TryRun(string[] args, out int exitCode)
    {
        exitCode = 0;
        var isHook = false;
        foreach (var arg in args)
        {
            if (Array.IndexOf(HookFlags, arg) >= 0)
            {
                isHook = true;
                break;
            }
        }
        if (!isHook)
        {
            return false;
        }

        var localAppData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        var logDir = Path.Combine(localAppData, "GleanIt", "logs");
        Directory.CreateDirectory(logDir);
        var logPath = Path.Combine(logDir, "velopack-hook.log");
        using var log = new StreamWriter(logPath, append: true) { AutoFlush = true };
        log.WriteLine($"[{DateTimeOffset.UtcNow:O}] velopack hook {string.Join(' ', args)}");

        var qz = Path.Combine(AppContext.BaseDirectory, "qz.exe");
        if (!File.Exists(qz))
        {
            log.WriteLine($"missing qz.exe: {qz}");
            exitCode = 1;
            return true;
        }

        var startInfo = new ProcessStartInfo(qz)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        };
        foreach (var arg in args)
        {
            startInfo.ArgumentList.Add(arg);
        }

        try
        {
            using var process = Process.Start(startInfo);
            if (process is null)
            {
                log.WriteLine("Process.Start returned null");
                exitCode = 1;
                return true;
            }

            var stdout = process.StandardOutput.ReadToEndAsync();
            var stderr = process.StandardError.ReadToEndAsync();
            var exited = process.WaitForExit(HookTimeoutMs);
            if (!exited)
            {
                log.WriteLine($"qz.exe exceeded {HookTimeoutMs}ms; killing process tree");
                try
                {
                    process.Kill(entireProcessTree: true);
                }
                catch (Exception e) when (e is InvalidOperationException or Win32Exception or AggregateException)
                {
                    log.WriteLine($"could not kill qz.exe cleanly: {e.Message}");
                }
                process.WaitForExit(OutputDrainMs);
            }

            try
            {
                Task.WaitAll([stdout, stderr], TimeSpan.FromMilliseconds(OutputDrainMs));
            }
            catch (AggregateException e)
            {
                log.WriteLine($"output drain failed: {e.Message}");
            }
            if (stdout.IsCompletedSuccessfully)
            {
                log.Write(stdout.Result);
            }
            else
            {
                log.WriteLine("<stdout not drained>");
            }
            if (stderr.IsCompletedSuccessfully)
            {
                log.Write(stderr.Result);
            }
            else
            {
                log.WriteLine("<stderr not drained>");
            }

            exitCode = exited ? process.ExitCode : 1;
            log.WriteLine($"qz.exe exit {exitCode}");
            return true;
        }
        catch (Exception e) when (e is Win32Exception or InvalidOperationException)
        {
            log.WriteLine($"could not start qz.exe: {e.Message}");
            exitCode = 1;
            return true;
        }
    }
}
