//! 宿主与平台差异：默认命令解释器等跨平台约定。

/// 默认命令解释器及其「执行一段命令字符串」参数。
///
/// Unix 用 `/bin/sh -c`；Windows 用 `cmd /d /s /c`（`/d` 跳过 AutoRun，
/// `/s` 保留引号原样，`/c` 执行后退出）。
#[cfg(windows)]
pub const DEFAULT_SHELL: (&str, &[&str]) = ("cmd", &["/d", "/s", "/c"]);
#[cfg(not(windows))]
pub const DEFAULT_SHELL: (&str, &[&str]) = ("/bin/sh", &["-c"]);

/// 返回当前平台的默认命令解释器与其参数。
#[must_use]
pub const fn default_shell() -> (&'static str, &'static [&'static str]) {
    DEFAULT_SHELL
}

#[cfg(test)]
mod tests {
    use super::default_shell;

    #[test]
    fn default_shell_is_platform_specific() {
        let (program, args) = default_shell();
        #[cfg(windows)]
        {
            assert_eq!(program, "cmd");
            assert_eq!(args, ["/d", "/s", "/c"].as_slice());
        }
        #[cfg(unix)]
        {
            assert_eq!(program, "/bin/sh");
            assert_eq!(args, ["-c"].as_slice());
        }
        assert!(!program.is_empty());
        assert!(!args.is_empty());
    }
}
