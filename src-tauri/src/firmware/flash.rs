//! Builds the command lines that flash, erase, inspect and recover a chip.

use super::chip::get;
use super::image::{parse_address, Firmware};
use super::tools::{find_tool, METHODS};
use crate::util::{err, hex, Result};

fn argv(head: &[String], rest: &[&str]) -> Vec<String> {
    head.iter().cloned().chain(rest.iter().map(|s| s.to_string())).collect()
}

pub fn build_commands(
    chip_key: &str,
    method: &str,
    action: &str,
    port: &str,
    files: &[Firmware],
    baud: u64,
) -> Result<Vec<Vec<String>>> {
    let chip = get(chip_key)?;
    if !chip.methods().contains(&method) {
        return err(format!("{} does not support this flashing method", chip.label));
    }
    if !["flash", "erase", "info", "recover"].contains(&action) {
        return err("Invalid action");
    }
    let (_, label, exe, hint) = METHODS.iter().find(|m| m.0 == method).copied().ok_or("Unknown flashing method")?;
    let tool = find_tool(exe).ok_or_else(|| format!("{exe} is not installed. {hint}"))?;
    if action == "flash" && files.is_empty() {
        return err("No firmware file added");
    }
    let t = vec![tool.clone()];
    let mut cmds: Vec<Vec<String>> = Vec::new();

    match method {
        "esptool" => {
            if port.is_empty() || port == "demo" {
                return err("Select a real serial port to flash an ESP");
            }
            let head = argv(&t, &["--chip", chip.key, "--port", port, "--baud", &baud.to_string()]);
            match action {
                "erase" => cmds.push(argv(&head, &["erase_flash"])),
                "info" => cmds.push(argv(&head, &["flash_id"])),
                "flash" => {
                    let mut cmd = argv(&head, &["write_flash", "-z"]);
                    for f in files {
                        if !f.has_ext(".bin") {
                            return err("esptool only flashes .bin files");
                        }
                        cmd.push(hex(parse_address(&f.address)?));
                        cmd.push(f.path.clone());
                    }
                    cmds.push(cmd);
                }
                _ => {}
            }
        }
        "nrfjprog" => {
            let head = argv(&t, &["-f", chip.nrf_family]);
            match action {
                "erase" => cmds.push(argv(&head, &["--eraseall"])),
                "info" => cmds.push(argv(&head, &["--deviceversion"])),
                "recover" => cmds.push(argv(&head, &["--recover"])),
                _ => {
                    for f in files {
                        if !f.has_ext(".hex") {
                            return err("nrfjprog needs a .hex file");
                        }
                        cmds.push(argv(&head, &["--program", &f.path, "--sectorerase", "--verify"]));
                    }
                    cmds.push(argv(&head, &["--reset"]));
                }
            }
        }
        "nrfutil" => {
            let head = argv(&t, &["device"]);
            match action {
                "erase" => cmds.push(argv(&head, &["erase"])),
                "info" => cmds.push(argv(&head, &["device-info"])),
                "recover" => cmds.push(argv(&head, &["recover"])),
                _ => {
                    for f in files {
                        if !f.has_ext(".hex") {
                            return err("nrfutil needs a .hex file");
                        }
                        let options = "chip_erase_mode=ERASE_RANGES_TOUCHED_BY_FIRMWARE,verify=VERIFY_READ,reset=RESET_SYSTEM";
                        cmds.push(argv(&head, &["program", "--firmware", &f.path, "--options", options]));
                    }
                }
            }
        }
        "pyocd" => match action {
            "erase" => cmds.push(argv(&t, &["erase", "--chip", "-t", chip.target])),
            "info" => cmds.push(argv(&t, &["list"])),
            "flash" => {
                for f in files {
                    let mut cmd = argv(&t, &["flash", "-t", chip.target]);
                    if let Some(a) = f.bin_address()? {
                        cmd.extend(["--base-address".to_string(), hex(a)]);
                    }
                    cmd.push(f.path.clone());
                    cmds.push(cmd);
                }
            }
            _ => {}
        },
        "openocd" => {
            let cfg = format!("target/{}.cfg", chip.openocd);
            let head = argv(&t, &["-f", "interface/stlink.cfg", "-f", &cfg]);
            match action {
                "erase" => cmds.push(argv(&head, &["-c", &format!("init; reset halt; {} mass_erase 0; exit", chip.openocd)])),
                "info" => cmds.push(argv(&head, &["-c", "init; reset halt; flash probe 0; exit"])),
                "flash" => {
                    for f in files {
                        let suffix = f.bin_address()?.map(|a| format!(" {}", hex(a))).unwrap_or_default();
                        // Braces keep Tcl from splitting paths that contain spaces.
                        cmds.push(argv(&head, &["-c", &format!("program {{{}}}{suffix} verify reset exit", f.path)]));
                    }
                }
                _ => {}
            }
        }
        "cubeprog" => {
            let head = argv(&t, &["-c", "port=SWD"]);
            match action {
                "erase" => cmds.push(argv(&head, &["-e", "all"])),
                "info" => cmds.push(head),
                "flash" => {
                    for f in files {
                        let mut cmd = argv(&head, &["-w", &f.path]);
                        if let Some(a) = f.bin_address()? {
                            cmd.push(hex(a));
                        }
                        cmds.push(argv(&cmd, &["-v", "-rst"]));
                    }
                }
                _ => {}
            }
        }
        "stflash" => match action {
            "erase" => cmds.push(argv(&t, &["erase"])),
            "info" => cmds.push(vec![find_tool("st-info").unwrap_or_else(|| "st-info".into()), "--probe".into()]),
            "flash" => {
                for f in files {
                    if f.has_ext(".elf") {
                        return err("st-flash needs a .hex or .bin file");
                    }
                    if f.has_ext(".hex") {
                        cmds.push(argv(&t, &["--reset", "--format", "ihex", "write", &f.path]));
                    } else {
                        cmds.push(argv(&t, &["--reset", "write", &f.path, &hex(parse_address(&f.address)?)]));
                    }
                }
            }
            _ => {}
        },
        "dfu" => match action {
            "info" => cmds.push(argv(&t, &["-l"])),
            "flash" => {
                for f in files {
                    if !f.has_ext(".bin") {
                        return err("DFU needs a .bin file");
                    }
                    let at = format!("{}:leave", hex(parse_address(&f.address)?));
                    cmds.push(argv(&t, &["-a", "0", "-s", &at, "-D", &f.path]));
                }
            }
            _ => {}
        },
        "picotool" => match action {
            "erase" => cmds.push(argv(&t, &["erase"])),
            "info" => cmds.push(argv(&t, &["info", "-a"])),
            "flash" => {
                for f in files {
                    let mut cmd = argv(&t, &["load", "-v", "-x", &f.path]);
                    if let Some(a) = f.bin_address()? {
                        cmd.extend(["-o".to_string(), hex(a)]);
                    }
                    cmds.push(cmd);
                }
            }
            _ => {}
        },
        _ => {}
    }

    if cmds.is_empty() {
        return err(format!("{label} does not support this action"));
    }
    Ok(cmds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, address: &str, size: u64, chip_id: Option<u16>) -> Firmware {
        Firmware { name: name.into(), path: format!("/x/{name}"), address: address.into(), size, chip_id, ..Default::default() }
    }

    #[test]
    fn esptool_command() {
        if find_tool("esptool").is_none() {
            return;
        }
        let cmds =
            build_commands("esp32c3", "esptool", "flash", "/dev/cu.x", &[file("app.bin", "0x10000", 1, None)], 460800).unwrap();
        assert_eq!(cmds[0][cmds[0].len() - 3..], ["-z", "0x10000", "/x/app.bin"]);
    }
}
