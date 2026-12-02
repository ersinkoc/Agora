//! `interface_addresses`: the system lists this machine's addresses (Linux, macOS and Windows alike).

#[test]
fn the_machines_addresses_are_listed_or_the_refusal_says_why() {
    match agora_platform::interface_addresses() {
        Ok(list) => {
            println!("{} interface addresses", list.len());
            for a in &list {
                println!(
                    "  {} {} /{} up={} loopback={} index={}",
                    a.name, a.ip, a.prefix_len, a.up, a.loopback, a.index
                );
                let max = if a.ip.is_ipv4() { 32 } else { 128 };
                assert!(a.prefix_len <= max, "{a:?}");
            }
            // M7.5: each address names its interface's index (an IPv6 multicast or link-local address needs it), the same for every
            // address of one interface. On Windows an adapter that is down may not have one yet, so only the addresses of adapters
            // that are up are held to it there.
            for a in list.iter().filter(|a| cfg!(unix) || a.up) {
                assert!(a.index > 0, "no index: {a:?}");
                assert!(
                    list.iter()
                        .filter(|b| b.name == a.name)
                        .all(|b| b.index == a.index),
                    "{list:?}"
                );
            }
            // A machine with a loopback interface (every Unix; Windows lists its loopback adapter as well) shows it.
            if cfg!(unix) {
                assert!(
                    list.iter().any(|a| a.loopback && a.ip.is_loopback()),
                    "no loopback address in {list:?}"
                );
            }
            if list.is_empty() {
                println!(
                    "empty: the system listed no unicast addresses (no adapter is configured)"
                );
            }
        }
        Err(e) => panic!("the system refused to list its interfaces: {e}"),
    }
}
