//! Read-only smoke test against real hardware:
//! `cargo run -p riden --example probe -- <port>`
use riden::{Device, LinkConfig};

fn main() -> riden::Result<()> {
    let Some(port) = std::env::args().nth(1) else {
        eprintln!("usage: cargo run -p riden --example probe -- <port>");
        std::process::exit(2);
    };
    let mut dev = Device::open(&port, LinkConfig::default())?;
    println!("register 0: {}", dev.read_registers(0, 1)?[0]);
    let info = dev.info()?;
    println!(
        "{} serial {} firmware {}",
        info.model.name,
        info.serial,
        info.firmware()
    );
    println!("{:#?}", dev.snapshot()?);
    Ok(())
}
