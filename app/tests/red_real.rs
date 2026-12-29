//! Usa la tarjeta de red de verdad. Windows puede mostrar su aviso del
//! firewall, por eso no se ejecuta por defecto:
//! cargo test --test red_real -- --ignored --nocapture

use nexodrop::{
    device_discovery::{Announce, Discovery},
    firewall, network_monitor,
};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

fn announce(c: char, port: u16) -> Announce {
    Announce { id: c.to_string().repeat(64), name: format!("Prueba {c}"), user: "yo".into(), port, udp_port: port, loopback: false }
}

/// Cada uno con su puerto UDP: el saludo por difusión no llega al otro, así que
/// si se ven es gracias a mDNS.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn mdns_finds_and_forgets() {
    assert!(network_monitor::connected(), "sin red");
    let (tx, _rx) = mpsc::unbounded_channel();
    let a = Discovery::start(announce('a', 47911), tx.clone()).await.unwrap();
    let b = Discovery::start(announce('b', 47912), tx).await.unwrap();
    let t = Instant::now();
    let sees = |d: &Discovery, c: char| d.peers().iter().any(|p| p.id.starts_with(c) && p.name == format!("Prueba {c}"));
    while !(sees(&a, 'b') && sees(&b, 'a')) {
        assert!(t.elapsed() < Duration::from_secs(15), "a: {:?} b: {:?}", a.peers(), b.peers());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    println!("encontrados por mDNS en {:?}", t.elapsed());
    let addrs = a.address_book()(&"b".repeat(64));
    assert!(!addrs.is_empty() && addrs.iter().all(|s| s.port() == 47912), "{addrs:?}");
    // Sigue en la lista tras varias comprobaciones, aunque haya silencio.
    tokio::time::sleep(Duration::from_secs(36)).await;
    assert!(sees(&a, 'b') && sees(&b, 'a'), "se ha perdido un equipo que sigue abierto");
    let t = Instant::now();
    b.stop().await;
    while sees(&a, 'b') {
        assert!(t.elapsed() < Duration::from_secs(8), "no desaparece");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    println!("retirado {:?} después de cerrar", t.elapsed());
    a.stop().await;
}

#[test]
#[ignore]
fn firewall_can_be_read() {
    let s = firewall::status(&std::env::current_exe().unwrap()).unwrap();
    println!("este programa: {s:?}");
    let known = std::path::Path::new(r"C:\Windows\System32\svchost.exe");
    println!("svchost: {:?}", firewall::status(known).unwrap());
}
