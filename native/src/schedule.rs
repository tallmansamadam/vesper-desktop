//! Always-on schedules, backed by the OS's own scheduler.
//!
//! Each schedule is a real OS task that runs `vesper --apply "<scene>"` at a
//! time of day, so it fires even when the app is closed: a Task Scheduler
//! entry (`schtasks`) on Windows, while the user is logged in, or a systemd
//! user timer on Linux. Neither needs elevation. The task metadata is also
//! mirrored to schedules.json so the app can list and manage them without
//! parsing the scheduler's output.

use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};

pub const DAY_CODES: [&str; 7] = ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];

pub struct Schedule {
    pub id: String,
    pub scene: String,
    pub hour: u32,
    pub minute: u32,
    pub days: [bool; 7], // Mon..Sun
}

impl Schedule {
    pub fn task_name(&self) -> String {
        format!("Vesper_{}", self.id)
    }

    pub fn time_str(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    pub fn days_label(&self) -> String {
        if self.days.iter().all(|&d| d) || self.days.iter().all(|&d| !d) {
            return "Every day".into();
        }
        DAY_CODES
            .iter()
            .zip(self.days)
            .filter(|(_, on)| *on)
            .map(|(c, _)| *c)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub fn load(path: &Path) -> Vec<Schedule> {
    let mut out = Vec::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        return out;
    };
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(crate::config::strip_bom(&text))
    else {
        return out;
    };
    for it in arr {
        let mut days = [false; 7];
        if let Some(a) = it.get("days").and_then(Value::as_array) {
            for (i, d) in a.iter().take(7).enumerate() {
                days[i] = d.as_bool().unwrap_or(false);
            }
        }
        out.push(Schedule {
            id: it.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            scene: it.get("scene").and_then(Value::as_str).unwrap_or("").to_string(),
            hour: it.get("hour").and_then(Value::as_u64).unwrap_or(7) as u32,
            minute: it.get("minute").and_then(Value::as_u64).unwrap_or(0) as u32,
            days,
        });
    }
    out.retain(|s| !s.id.is_empty() && !s.scene.is_empty());
    out
}

pub fn save(path: &Path, list: &[Schedule]) {
    let arr: Vec<Value> = list
        .iter()
        .map(|s| {
            json!({
                "id": s.id, "scene": s.scene, "hour": s.hour, "minute": s.minute,
                "days": s.days.to_vec(),
            })
        })
        .collect();
    let _ = std::fs::write(
        path,
        serde_json::to_string_pretty(&Value::Array(arr)).unwrap_or_default(),
    );
}

pub use imp::{create_task, delete_task, NOTE};

fn run(mut cmd: Command) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW - no console flash
    }
    match cmd.output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => {
            let msg = String::from_utf8_lossy(&o.stderr);
            let msg = if msg.trim().is_empty() {
                String::from_utf8_lossy(&o.stdout).trim().to_string()
            } else {
                msg.trim().to_string()
            };
            Err(if msg.is_empty() { "the system scheduler refused it".into() } else { msg })
        }
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::*;

    pub const NOTE: &str = "Runs via Windows Task Scheduler — fires even when Vesper is closed, \
                            while you're signed in.";

    /// Register (or replace) the OS task for a schedule.
    pub fn create_task(exe: &Path, s: &Schedule) -> Result<(), String> {
        let tr = format!("\"{}\" --apply \"{}\"", exe.display(), s.scene);
        let mut cmd = Command::new("schtasks");
        cmd.args(["/create", "/tn", &s.task_name(), "/tr", &tr, "/f", "/st", &s.time_str()]);
        if s.days.iter().all(|&d| d) || s.days.iter().all(|&d| !d) {
            cmd.args(["/sc", "DAILY"]);
        } else {
            let d = DAY_CODES
                .iter()
                .zip(s.days)
                .filter(|(_, on)| *on)
                .map(|(c, _)| *c)
                .collect::<Vec<_>>()
                .join(",");
            cmd.args(["/sc", "WEEKLY", "/d", &d]);
        }
        run(cmd)
    }

    pub fn delete_task(id: &str) -> Result<(), String> {
        let mut cmd = Command::new("schtasks");
        cmd.args(["/delete", "/tn", &format!("Vesper_{id}"), "/f"]);
        run(cmd)
    }
}

/// systemd user timers: a `.timer` that says when and a `.service` that says
/// what, both in the user's own unit directory.
#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::path::PathBuf;

    pub const NOTE: &str = "Runs via systemd timers — fires even when Vesper is closed.";

    fn unit_dir() -> Result<PathBuf, String> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .ok_or("no home directory")?;
        Ok(base.join("systemd").join("user"))
    }

    fn systemctl(args: &[&str]) -> Result<(), String> {
        let mut cmd = Command::new("systemctl");
        cmd.arg("--user").args(args);
        run(cmd)
    }

    /// Quote one word of an ExecStart line: systemd expands `%` and `$`, and
    /// takes backslash escapes inside double quotes.
    fn quote(s: &str) -> String {
        let mut out = String::from("\"");
        for c in s.chars() {
            match c {
                '"' | '\\' => out.extend(['\\', c]),
                '%' | '$' => out.extend([c, c]),
                c if c.is_control() => {}
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }

    pub fn service_text(exe: &Path, s: &Schedule) -> String {
        // The running binary reads as "... (deleted)" after a package upgrade.
        let exe = exe.display().to_string();
        let exe = exe.strip_suffix(" (deleted)").unwrap_or(&exe);
        format!(
            "[Unit]\nDescription=Vesper schedule {}\n\n\
             [Service]\nType=oneshot\nExecStart={} --apply {}\n",
            s.time_str(),
            quote(exe),
            quote(&s.scene)
        )
    }

    pub fn timer_text(s: &Schedule) -> String {
        let daily = s.days.iter().all(|&d| d) || s.days.iter().all(|&d| !d);
        let names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        let days: Vec<&str> =
            names.iter().zip(s.days).filter(|(_, on)| *on).map(|(n, _)| *n).collect();
        let prefix = if daily { String::new() } else { format!("{} ", days.join(",")) };
        // systemd batches timers within a minute unless told otherwise.
        format!(
            "[Unit]\nDescription=Vesper schedule {t}\n\n\
             [Timer]\nOnCalendar={prefix}*-*-* {t}:00\nAccuracySec=1s\n\n\
             [Install]\nWantedBy=timers.target\n",
            t = s.time_str()
        )
    }

    /// Register (or replace) the OS task for a schedule.
    pub fn create_task(exe: &Path, s: &Schedule) -> Result<(), String> {
        let dir = unit_dir()?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let name = s.task_name();
        std::fs::write(dir.join(format!("{name}.service")), service_text(exe, s))
            .and_then(|_| std::fs::write(dir.join(format!("{name}.timer")), timer_text(s)))
            .map_err(|e| e.to_string())?;
        let done = systemctl(&["daemon-reload"])
            .and_then(|_| systemctl(&["enable", "--now", &format!("{name}.timer")]));
        if let Err(e) = done {
            remove_files(&s.id);
            return Err(e);
        }
        // Keep user timers running with nobody signed in. Best effort: without
        // it they still fire while signed in, which a Pi desktop always is.
        let _ = run({
            let mut c = Command::new("loginctl");
            c.args(["--no-ask-password", "enable-linger"]);
            c
        });
        Ok(())
    }

    fn remove_files(id: &str) {
        if let Ok(dir) = unit_dir() {
            for ext in ["timer", "service"] {
                let _ = std::fs::remove_file(dir.join(format!("Vesper_{id}.{ext}")));
            }
        }
    }

    pub fn delete_task(id: &str) -> Result<(), String> {
        let stopped = systemctl(&["disable", "--now", &format!("Vesper_{id}.timer")]);
        remove_files(id);
        let _ = systemctl(&["daemon-reload"]);
        stopped
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn sched(scene: &str, days: [bool; 7]) -> Schedule {
            Schedule { id: "1".into(), scene: scene.into(), hour: 18, minute: 5, days }
        }

        #[test]
        fn units_say_when_and_what() {
            let daily = timer_text(&sched("Relax", [true; 7]));
            assert!(daily.contains("OnCalendar=*-*-* 18:05:00\n"), "{daily}");
            let some = timer_text(&sched("Relax", [true, false, false, false, true, false, false]));
            assert!(some.contains("OnCalendar=Mon,Fri *-*-* 18:05:00\n"), "{some}");
            let svc = service_text(Path::new("/usr/bin/vesper (deleted)"), &sched("50% \"Mood\" $x", [true; 7]));
            assert!(
                svc.contains(r#"ExecStart="/usr/bin/vesper" --apply "50%% \"Mood\" $$x""#),
                "{svc}"
            );
        }
    }
}
