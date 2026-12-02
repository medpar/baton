//! Read-only hardware probe: lists Easy-Switch devices and DDC monitors.
fn main() {
    println!("== HID++ interfaces ==");
    match baton_sys::hid::scan() {
        Ok(c) => {
            for d in &c {
                println!(
                    "  {:?} pid={:04x} bt={} path={:?}",
                    d.product, d.product_id, d.bluetooth, d.path
                );
            }
        }
        Err(e) => println!("  scan error: {e}"),
    }
    println!("== Easy-Switch devices ==");
    for d in baton_sys::hid::probe_all() {
        println!(
            "  {} unit={} channel={}/{} battery={:?} hosts={:?}",
            d.name,
            d.unit_id,
            d.host.current + 1,
            d.host.host_count,
            d.battery,
            d.hosts
        );
    }
    println!("== Input ==");
    println!("  lid closed: {}", baton_sys::platform::lid_closed());
    println!(
        "  external devices in use: {:?}",
        baton_sys::hid::external_input()
    );
    println!("== Displays ==");
    for d in baton_sys::platform::displays() {
        println!("  {:?}", d);
    }
    println!("== DDC monitors ==");
    for m in baton_sys::platform::ddc_monitors() {
        println!(
            "  {} input={:?}",
            m.name,
            m.input.map(|i| format!("0x{i:02X}"))
        );
    }
    println!(
        "== Permissions ==\n  {:?}",
        baton_sys::platform::permissions()
    );
    println!("== Computer ==\n  {}", baton_sys::platform::computer_name());
}
