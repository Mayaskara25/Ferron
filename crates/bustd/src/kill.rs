use std::ffi::OsStr;
use std::fs::{self, DirEntry};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::time::Instant;

use libc::{SIGKILL, SIGTERM};

use crate::cli;

use crate::error::{Error, Result};
use crate::process::Process;

pub struct Victim {
    process: Process,
    handle: OwnedFd,
    name: String,
}

fn protected(comm: &str) -> bool {
    matches!(
        comm,
        "aether"
            | "ferron"
            | "ferron-shell"
            | "ferron-services"
            | "bustd"
            | "systemd"
            | "systemd-coredum"
            | "dbus-broker"
            | "dbus-daemon"
            | "pipewire"
            | "wireplumber"
            | "Xwayland"
            | "oo7-daemon"
            | "ksecretd"
            | "kwalletd6"
            | "fprintd"
            | "systemd-logind"
            | "sshd"
            | "NetworkManager"
    )
}

fn rank(rss: i64, adjustment: i16) -> Option<i64> {
    // High Android oom adjustments can make a tiny helper outrank a
    // multi-GiB process. Preserve explicit protection and favor real relief.
    if adjustment < 0 || rss < 64 * 1024 {
        return None;
    }
    Some(rss.saturating_mul(1000 + i64::from(adjustment)))
}

pub fn choose_victim(
    proc_buf: &mut [u8],
    buf: &mut [u8],
    args: &cli::CommandLineArgs,
) -> Result<Victim> {
    let now = Instant::now();

    let processes = fs::read_dir("/proc/")?
        .filter_map(|e| e.ok())
        .filter_map(parse_pid_entry)
        .filter(|pid| *pid > 1)
        .filter_map(|pid| Process::from_pid(pid, proc_buf).ok());

    let mut victim: Option<(Victim, i64)> = None;
    for process in processes {
        #[cfg(feature = "glob-ignore")]
        {
            if let Some(patterns) = &args.ignored {
                match process.is_unkillable(buf, patterns) {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(err) => {
                        if args.verbose {
                            eprintln!(
                                "Failed to determine whether PID {} is unkillable: {err:?}",
                                process.pid
                            );
                        }
                        continue;
                    }
                }
            }
        }

        let cur_vm_rss_kib = match process.vm_rss_kib(buf) {
            Ok(vm_rss_kib) => vm_rss_kib,
            Err(err) => {
                if args.verbose {
                    eprintln!("Failed to fetch vm_rss_kib of {}: {err:?}", process.pid);
                }
                continue;
            }
        };
        if cur_vm_rss_kib == 0 {
            // Current process is a kernel thread
            continue;
        }

        let cur_oom_score_adj = match process.oom_score_adj(buf) {
            Ok(oom_score_adj) => oom_score_adj,
            Err(err) => {
                if args.verbose {
                    eprintln!("Failed to fetch oom_score_adj of {}: {err:?}", process.pid);
                }
                continue;
            }
        };

        let Some(score) = rank(cur_vm_rss_kib, cur_oom_score_adj) else {
            continue;
        };
        if victim.as_ref().is_some_and(|(_, best)| score <= *best) {
            continue;
        }
        // Hold a pidfd while selecting and signalling so a recycled PID
        // cannot receive an escalation intended for an exited process.
        let raw = unsafe { libc::syscall(libc::SYS_pidfd_open, process.pid, 0u32) };
        if raw < 0 {
            continue;
        }
        let handle = unsafe { OwnedFd::from_raw_fd(raw as i32) };
        let Ok(name) = process.comm(buf) else {
            continue;
        };
        let name = name.trim();
        if protected(name) || name.is_empty() {
            continue;
        }
        let name = name.chars().filter(|c| !c.is_control()).collect();
        if process.oom_score_adj(buf).ok() != Some(cur_oom_score_adj)
            || process.vm_rss_kib(buf).unwrap_or(0) < 64 * 1024
        {
            continue;
        }
        victim = Some((
            Victim {
                process,
                handle,
                name,
            },
            score,
        ));
    }
    if args.verbose {
        println!("Victim selection took {} ms", now.elapsed().as_millis());
    }
    victim
        .map(|v| v.0)
        .ok_or(Error::ProcessNotFound("choose_victim"))
}

impl Victim {
    fn signal(&self, signal: i32) -> Result<()> {
        let ret = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                self.handle.as_raw_fd(),
                signal,
                std::ptr::null::<libc::siginfo_t>(),
                0u32,
            )
        };
        if ret < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(())
    }
    fn exited(&self, timeout: i32) -> Result<bool> {
        let mut fd = libc::pollfd {
            fd: self.handle.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let result = unsafe { libc::poll(&mut fd, 1, timeout) };
        if result < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(fd.revents & (libc::POLLIN | libc::POLLHUP) != 0)
    }
}

pub fn kill_and_wait(victim: Victim) -> Result<bool> {
    if victim.exited(0)? {
        return Ok(false);
    }
    victim.signal(SIGTERM)?;
    if !victim.exited(500)? {
        victim.signal(SIGKILL)?;
        if !victim.exited(750)? {
            return Ok(false);
        }
    }
    println!("[bustd-closed] {} {}", victim.process.pid, victim.name);
    Ok(true)
}

#[test]
fn prefer_large_apps_over_tiny_helpers() {
    assert!(rank(2 * 1024 * 1024, 0) > rank(80 * 1024, 950));
    assert!(rank(4096, 1000).is_none());
    assert!(rank(1024 * 1024, -1000).is_none());
    assert!(protected("ferron-shell"));
    assert!(protected("systemd-coredum"));
}

fn parse_pid(name: &OsStr) -> Option<u32> {
    let bytes = name.as_bytes();

    if bytes.is_empty() {
        return None;
    }

    bytes.iter().try_fold(0_u32, |pid, &byte| {
        let digit = byte.checked_sub(b'0')?;
        if digit > 9 {
            return None;
        }

        pid.checked_mul(10)?.checked_add(u32::from(digit))
    })
}

fn parse_pid_entry(entry: DirEntry) -> Option<u32> {
    parse_pid(&entry.file_name())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    use super::parse_pid;

    #[test]
    fn parses_numeric_proc_entries() {
        assert_eq!(parse_pid(OsStr::new("0")), Some(0));
        assert_eq!(parse_pid(OsStr::new("12345")), Some(12345));
        assert_eq!(parse_pid(OsStr::new("4294967295")), Some(u32::MAX));
    }

    #[test]
    fn rejects_non_numeric_proc_entries() {
        assert_eq!(parse_pid(OsStr::new("")), None);
        assert_eq!(parse_pid(OsStr::new("self")), None);
        assert_eq!(parse_pid(OsStr::new("12a")), None);
        assert_eq!(parse_pid(OsStr::new("+12")), None);
        assert_eq!(parse_pid(OsStr::new(" 12")), None);
        assert_eq!(parse_pid(OsStr::from_bytes(b"\xff")), None);
    }

    #[test]
    fn rejects_pid_overflow() {
        assert_eq!(parse_pid(OsStr::new("4294967296")), None);
    }
}
