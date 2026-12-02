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

    private const int InstallHookTimeoutMs = 25_000;
    private const int UpdateHookTimeoutMs = 10_000;
    private const int OutputDrainMs = 2_000;

    public static bool TryRun(string[] args, out int exitCode)
    {
        exitCode = 0;
        string? hook = null;
        foreach (var arg in args)
        {
            if (Array.IndexOf(HookFlags, arg) >= 0)
            {
                hook = arg;
                break;
            }
        }
        if (hook is null)
        {
            return false;
        }
        var timeoutMs = hook is "--veloapp-updated" or "--veloapp-obsolete"
            ? UpdateHookTimeoutMs
            : InstallHookTimeoutMs;

        var log = TryOpenLog();
        try
        {
            Log(log, $"[{DateTimeOffset.UtcNow:O}] velopack hook {string.Join(' ', args)}");

            var qz = Path.Combine(AppContext.BaseDirectory, "qz.exe");
            if (!File.Exists(qz))
            {
                Log(log, $"missing qz.exe: {qz}");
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
                    Log(log, "Process.Start returned null");
                    exitCode = 1;
                    return true;
                }

                var stdout = process.StandardOutput.ReadToEndAsync();
                var stderr = process.StandardError.ReadToEndAsync();
                var exited = process.WaitForExit(timeoutMs);
                if (!exited)
                {
                    Log(log, $"qz.exe exceeded {timeoutMs}ms; killing process tree");
                    try
                    {
                        process.Kill(entireProcessTree: true);
                    }
                    catch (Exception e) when (e is InvalidOperationException or Win32Exception or AggregateException)
                    {
                        Log(log, $"could not kill qz.exe cleanly: {e.Message}");
                    }
                    process.WaitForExit(OutputDrainMs);
                }

                try
                {
                    Task.WaitAll([stdout, stderr], TimeSpan.FromMilliseconds(OutputDrainMs));
                }
                catch (AggregateException e)
                {
                    Log(log, $"output drain failed: {e.Message}");
                }
                if (stdout.IsCompletedSuccessfully)
                {
                    Log(log, stdout.Result);
                }
                else
                {
                    Log(log, "<stdout not drained>");
                }
                if (stderr.IsCompletedSuccessfully)
                {
                    Log(log, stderr.Result);
                }
                else
                {
                    Log(log, "<stderr not drained>");
                }

                exitCode = exited ? process.ExitCode : 1;
                Log(log, $"qz.exe exit {exitCode}");
                return true;
            }
            catch (Exception e) when (e is Win32Exception or InvalidOperationException)
            {
                Log(log, $"could not start qz.exe: {e.Message}");
                exitCode = 1;
                return true;
            }
        }
        finally
        {
            try
            {
                log?.Dispose();
            }
            catch (Exception)
            {
                // 日志只是诊断辅助；关闭失败不能改变钩子的退出码。
            }
        }
    }

    /// <summary>日志是诊断辅助：LOCALAPPDATA 不可用或不可写时必须继续转发 qz。</summary>
    private static StreamWriter? TryOpenLog()
    {
        try
        {
            var localAppData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            var logDir = Path.Combine(localAppData, "GleanIt", "logs");
            Directory.CreateDirectory(logDir);
            return new StreamWriter(Path.Combine(logDir, "velopack-hook.log"), append: true) { AutoFlush = true };
        }
        catch (Exception)
        {
            return null;
        }
    }

    private static void Log(StreamWriter? log, string message)
    {
        try
        {
            log?.WriteLine(message);
        }
        catch (Exception)
        {
            // 写日志失败不能让安装/卸载钩子失败。
        }
    }
}
