//! One-time offline provisioning. Takes public material only; never reads or calls the registry.
use quetzalcoatl_crypto::{hex_decode_fixed, roster::Checkpoint};
use quetzalcoatl_daemon::registry_lease::LocalPins;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [flag, sub, agent, root, height, tip] = args.as_slice() else {
        return Err("usage: quetzalcoatl-registry-pin --confirm-out-of-band SUB_SHA256 AGENT_UUID ROOT_HEX HEIGHT TIP_HEX".into());
    };
    if flag != "--confirm-out-of-band" {
        return Err("independent confirmation required".into());
    }
    let home = std::env::var_os("QUETZALCOATL_HOME").ok_or("set QUETZALCOATL_HOME explicitly")?;
    LocalPins::at(std::path::Path::new(&home)).confirm(
        &hex_decode_fixed("sub", sub)?,
        agent.parse()?,
        &hex_decode_fixed("root", root)?,
        &Checkpoint {
            height: height.parse()?,
            tip: tip.clone(),
        },
    )?;
    println!("Public registry anchor retained locally.");
    Ok(())
}
