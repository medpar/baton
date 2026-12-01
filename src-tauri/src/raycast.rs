//! Raycast script commands. They call this executable's CLI, so they work
//! wherever Baton is installed.

use std::path::PathBuf;

use baton_engine::Snapshot;

use crate::paths;

struct Script {
    file: String,
    title: String,
    description: String,
    icon: &'static str,
    args: String,
    argument: Option<&'static str>,
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

fn scripts(s: &Snapshot) -> Vec<Script> {
    let mut v = vec![
        Script {
            file: "baton-switch-next.sh".into(),
            title: "Switch to Next Computer".into(),
            description: "Move mouse, keyboard and monitor to the next computer".into(),
            icon: "🔀",
            args: "switch next".into(),
            argument: None,
        },
        Script {
            file: "baton-use-this.sh".into(),
            title: format!("Use {}", s.this.name),
            description: "Bring mouse, keyboard and monitor back to this computer".into(),
            icon: "💻",
            args: "switch this".into(),
            argument: None,
        },
        Script {
            file: "baton-switch-to.sh".into(),
            title: "Switch to Computer".into(),
            description: "Move mouse, keyboard and monitor to a computer by name".into(),
            icon: "➡️",
            args: "switch".into(),
            argument: Some("Computer name"),
        },
        Script {
            file: "baton-monitor-next.sh".into(),
            title: "Switch Monitor Input".into(),
            description: "Show the next computer on the monitor (mouse and keyboard stay)".into(),
            icon: "🖥️",
            args: "monitor next".into(),
            argument: None,
        },
        Script {
            file: "baton-toggle-lock.sh".into(),
            title: "Lock or Unlock Pointer".into(),
            description: "Keep the pointer on this computer (screen edges do nothing)".into(),
            icon: "🔒",
            args: "lock".into(),
            argument: None,
        },
        Script {
            file: "baton-toggle-pause.sh".into(),
            title: "Pause or Resume Baton".into(),
            description: "Stop or resume all switching and forwarding".into(),
            icon: "⏸️",
            args: "pause".into(),
            argument: None,
        },
        Script {
            file: "baton-take-back.sh".into(),
            title: "Take Control Back".into(),
            description: "Emergency: stop forwarding and use this computer".into(),
            icon: "🛟",
            args: "take-back".into(),
            argument: None,
        },
        Script {
            file: "baton-status.sh".into(),
            title: "Baton Status".into(),
            description: "Which computer is in use".into(),
            icon: "ℹ️",
            args: "status".into(),
            argument: None,
        },
    ];
    for p in &s.peers {
        v.push(Script {
            file: format!("baton-switch-to-{}.sh", slug(&p.name)),
            title: format!("Switch to {}", p.name),
            description: format!("Move mouse, keyboard and monitor to {}", p.name),
            icon: if p.os == baton_core::Os::Windows {
                "🪟"
            } else {
                "💻"
            },
            args: format!("switch {}", sh_quote(&p.name)),
            argument: None,
        });
    }
    v
}

fn render(sc: &Script, exe: &str) -> String {
    let arg_header = match sc.argument {
        Some(ph) => {
            format!("# @raycast.argument1 {{ \"type\": \"text\", \"placeholder\": \"{ph}\" }}\n")
        }
        None => String::new(),
    };
    let arg_use = if sc.argument.is_some() { " \"$1\"" } else { "" };
    format!(
        "#!/bin/bash\n\n# Required parameters:\n# @raycast.schemaVersion 1\n# @raycast.title {title}\n# @raycast.mode silent\n{arg_header}\n# Optional parameters:\n# @raycast.icon {icon}\n# @raycast.packageName Baton\n# @raycast.description {desc}\n\nBATON={exe}\nif [ ! -x \"$BATON\" ]; then\n  BATON=\"/Applications/Baton.app/Contents/MacOS/baton\"\nfi\nexec \"$BATON\" {args}{arg_use}\n",
        title = sc.title,
        icon = sc.icon,
        desc = sc.description,
        exe = sh_quote(exe),
        args = sc.args,
    )
}

/// Write the scripts and return their folder.
pub fn install(s: &Snapshot) -> Result<PathBuf, String> {
    let dir = paths::raycast_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .display()
        .to_string();
    // Remove scripts for computers that are no longer paired.
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("baton-switch-to-") && name.ends_with(".sh") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    for sc in scripts(s) {
        let path = dir.join(&sc.file);
        std::fs::write(&path, render(&sc, &exe)).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
        }
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_has_raycast_header_and_quotes_paths() {
        let sc = Script {
            file: "x.sh".into(),
            title: "Switch to HP".into(),
            description: "d".into(),
            icon: "🔀",
            args: "switch 'HP EliteBook'".into(),
            argument: None,
        };
        let out = render(&sc, "/Applications/Baton App.app/Contents/MacOS/baton");
        assert!(out.starts_with("#!/bin/bash"));
        assert!(out.contains("# @raycast.schemaVersion 1"));
        assert!(out.contains("BATON='/Applications/Baton App.app/Contents/MacOS/baton'"));
        assert!(out.contains("exec \"$BATON\" switch 'HP EliteBook'\n"));
        assert_eq!(slug("HP EliteBook 8 G1i"), "hp-elitebook-8-g1i");
    }
}
