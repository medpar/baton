//! Command-line interface. Used directly from a terminal and by the Raycast
//! script commands.

use baton_engine::{Command, Target};

use crate::ipc::{self, Request};

const HELP: &str = "Baton — pass keyboard, mouse and monitor between computers

USAGE:
    baton switch [next|previous|this|<computer>]   Move mouse, keyboard and monitor
    baton monitor [next|this|<computer>|<input>]    Switch only the monitor input
                                                    (<input>: hdmi1 hdmi2 dp1 dp2 usbc or 0x11)
    baton lock [on|off]                             Lock the pointer to this computer (toggle)
    baton pause [on|off]                            Pause or resume Baton (toggle)
    baton take-back                                 Take control back on this computer
    baton status [--json]                           Show which computer is in use
    baton settings [section]                        Open the settings window
    baton update [--check]                          Install the latest version (or only check)
    baton logs [computer]                           Print another computer's recent log
    baton quit                                      Quit Baton
    baton --version
";

fn target(args: &[String]) -> Target {
    let rest = args.join(" ");
    match rest.trim().to_lowercase().as_str() {
        "" | "next" => Target::Next,
        "prev" | "previous" => Target::Previous,
        "this" | "here" | "self" | "local" => Target::This,
        _ => Target::Peer(rest.trim().to_string()),
    }
}

pub fn parse_input(s: &str) -> Option<u16> {
    let s = s.trim().to_lowercase().replace([' ', '-', '_'], "");
    let v = match s.as_str() {
        "hdmi" | "hdmi1" => 0x11,
        "hdmi2" => 0x12,
        "dp" | "dp1" | "displayport" | "displayport1" => 0x0F,
        "dp2" | "displayport2" => 0x10,
        "usbc" | "typec" | "usbc1" | "thunderbolt" => 0x1B,
        "usbc2" | "typec2" => 0x1C,
        "dvi" | "dvi1" => 0x03,
        "vga" | "vga1" => 0x01,
        _ => {
            if let Some(h) = s.strip_prefix("0x") {
                return u16::from_str_radix(h, 16).ok();
            }
            return None;
        }
    };
    Some(v)
}

fn on_off(arg: Option<&String>) -> Option<bool> {
    match arg.map(|s| s.to_lowercase()).as_deref() {
        Some("on") | Some("true") | Some("1") | Some("yes") => Some(true),
        Some("off") | Some("false") | Some("0") | Some("no") => Some(false),
        _ => None,
    }
}

#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: attaching to the parent's console so CLI output is visible.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_console() {}

/// Run a CLI command. `None` means "not a CLI invocation, start the app".
pub fn run(args: &[String]) -> Option<i32> {
    let first = args.first()?.as_str();
    let rest: Vec<String> = args[1..]
        .iter()
        .filter(|a| !a.starts_with("--"))
        .cloned()
        .collect();
    let json = args.iter().any(|a| a == "--json");
    let req = match first {
        "switch" | "use" | "s" => Request::Command(Command::Switch {
            target: target(&rest),
        }),
        "monitor" | "m" => match rest.first().and_then(|s| parse_input(s)) {
            Some(input) => Request::Command(Command::MonitorInput { input }),
            None => Request::Command(Command::Monitor {
                target: target(&rest),
            }),
        },
        "lock" => Request::Command(match on_off(rest.first()) {
            Some(locked) => Command::SetLocked { locked },
            None => Command::ToggleLock,
        }),
        "unlock" => Request::Command(Command::SetLocked { locked: false }),
        "pause" => Request::Command(match on_off(rest.first()) {
            Some(paused) => Command::SetPaused { paused },
            None => Command::TogglePause,
        }),
        "resume" => Request::Command(Command::SetPaused { paused: false }),
        "take-back" | "takeback" => Request::Command(Command::TakeBack),
        "status" => Request::Status,
        "logs" | "log" => Request::Logs {
            peer: rest.join(" "),
        },
        "settings" | "open" => Request::Open(rest.first().cloned()),
        "quit" | "exit" => Request::Quit,
        "update" => Request::Update {
            install: !args.iter().any(|a| a == "--check"),
        },
        "help" | "--help" | "-h" => {
            attach_console();
            print!("{HELP}");
            return Some(0);
        }
        "--version" | "-V" | "version" => {
            attach_console();
            println!("baton {}", baton_core::APP_VERSION);
            return Some(0);
        }
        _ => return None,
    };
    attach_console();
    match ipc::request(&req) {
        Ok(reply) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&reply).unwrap_or_default()
                );
            } else if matches!(req, Request::Status) {
                println!("{}", reply.message);
                for c in &reply.computers {
                    let mark = if c.active { "●" } else { "○" };
                    let state = if c.this {
                        "this computer"
                    } else if c.connected {
                        "connected"
                    } else {
                        "offline"
                    };
                    println!("  {mark} {} ({state})", c.name);
                }
                if reply.paused {
                    println!("  Baton is paused");
                }
            } else {
                println!("{}", reply.message);
            }
            Some(if reply.ok { 0 } else { 1 })
        }
        Err(e) => {
            eprintln!("{e}");
            Some(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs() {
        assert_eq!(parse_input("HDMI-1"), Some(0x11));
        assert_eq!(parse_input("usb-c"), Some(0x1B));
        assert_eq!(parse_input("0x0f"), Some(0x0F));
        assert_eq!(parse_input("HP EliteBook"), None);
    }

    #[test]
    fn targets() {
        assert_eq!(target(&[]), Target::Next);
        assert_eq!(target(&["this".into()]), Target::This);
        assert_eq!(
            target(&["HP".into(), "EliteBook".into()]),
            Target::Peer("HP EliteBook".into())
        );
    }

    #[test]
    fn gui_args_are_not_cli() {
        assert_eq!(run(&[]), None);
        assert_eq!(run(&["--autostart".into()]), None);
    }
}
