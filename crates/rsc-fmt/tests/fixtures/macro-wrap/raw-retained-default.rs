fn main() {
    let device = "disk";
    let mut rows = Vec::new();
    rows.push(Some(format!(
        r"sys-devices-pci00:00-0000:000:07:00.1-usb2-2\x2d1-2\x2d1.3-2\x2d1.3:1.0-host2-target2:0:0-2:0:0:1-block-sdb{}",
        device
    )));
    rows.push(Some(format!(r"disk-{}", device)));
    println!("{}", rows[0].as_ref().unwrap());
}
