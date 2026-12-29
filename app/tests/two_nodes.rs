//! Dos nodos completos hablando por TCP + TLS real en este mismo equipo.

use nexodrop::{
    connection_manager::{self as cm, DialError},
    device_identity::Identity,
    node::{Config, Event, Node},
    protocol::{Control, FileMeta, Frame, Offer},
    settings::{Confirm, Duplicates, Settings},
    transfer_engine::{Cmd, State, View},
};
use std::{
    fs,
    net::{SocketAddr, UdpSocket},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
};

struct Side {
    node: Arc<Node>,
    dir: tempfile::TempDir,
    _events: mpsc::UnboundedReceiver<Event>,
}

impl Side {
    fn new(port: u16) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = mpsc::unbounded_channel();
        let cfg = Config {
            data_dir: dir.path().join("data"),
            default_download: dir.path().join("in"),
            port,
            loopback: true,
        };
        Self { node: Node::new(cfg, tx).unwrap(), dir, _events: rx }
    }
    fn inbox(&self) -> PathBuf {
        self.dir.path().join("in")
    }
    fn file(&self, name: &str, data: &[u8]) -> PathBuf {
        let p = self.dir.path().join("out").join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, data).unwrap();
        p
    }
    async fn set(&self, f: impl FnOnce(&mut Settings)) {
        let mut s = self.node.settings();
        f(&mut s);
        self.node.set_settings(s).await.unwrap();
    }
    async fn until(&self, id: &str, what: &str, ok: impl Fn(&View) -> bool) -> View {
        let limit = Instant::now() + Duration::from_secs(40);
        loop {
            let v = self.node.view(id);
            if let Some(v) = v.clone().filter(|v| ok(v)) {
                return v;
            }
            assert!(Instant::now() < limit, "esperando «{what}», último estado: {v:?}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    async fn state(&self, id: &str, s: State) -> View {
        self.until(id, &format!("{s:?}"), |v| v.state == s).await
    }
    fn accept(&self, id: &str, policy: Option<Duplicates>) {
        self.node.command(id, Cmd::Decide { accept: true, policy });
    }
    fn no_leftovers(&self) {
        assert!(!self.inbox().join(".nexodrop-tmp").exists(), "quedan temporales");
    }
}

fn free_port() -> u16 {
    UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

async fn pair() -> (Side, Side) {
    let port = free_port();
    let (a, b) = (Side::new(port), Side::new(port));
    a.node.start().await.unwrap();
    b.node.start().await.unwrap();
    let limit = Instant::now() + Duration::from_secs(5);
    while a.node.peers().await.is_empty() || b.node.peers().await.is_empty() {
        assert!(Instant::now() < limit, "no se han encontrado");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    (a, b)
}

fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x9e3779b97f4a7c15u64;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

fn same_tree(a: &Path, b: &Path) {
    let mut names: Vec<_> = fs::read_dir(a).unwrap().map(|e| e.unwrap().file_name()).collect();
    names.sort();
    let mut other: Vec<_> = fs::read_dir(b).unwrap().map(|e| e.unwrap().file_name()).collect();
    other.sort();
    assert_eq!(names, other);
    for n in names {
        let (x, y) = (a.join(&n), b.join(&n));
        if x.is_dir() {
            same_tree(&x, &y);
        } else {
            assert!(fs::read(&x).unwrap() == fs::read(&y).unwrap(), "{n:?} distinto");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_with_odd_names_arrives_identical() {
    let (a, b) = pair().await;
    let big = noise(9_000_000);
    a.file("Viaje/año 2024/ñandú & 日本 🎉.bin", &big);
    a.file("Viaje/vacío.txt", b"");
    a.file("Viaje/a/b/c/d/hondo.txt", b"hola");
    for i in 0..300 {
        a.file(&format!("Viaje/muchos/{i}.txt"), format!("n{i}").as_bytes());
    }
    fs::create_dir_all(a.dir.path().join("out/Viaje/carpeta vacía")).unwrap();
    let single = a.file("suelto.txt", b"uno");
    let old = std::time::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
    fs::File::options().write(true).open(&single).unwrap().set_modified(old).unwrap();

    let id = a.node.send(b.node.id(), vec![a.dir.path().join("out/Viaje"), single]).await.unwrap();
    let ask = b.state(&id, State::Asking).await;
    assert_eq!((ask.files_total, ask.items_total, ask.known), (304, 2, false));
    assert_eq!(ask.bytes_total, a.node.view(&id).unwrap().bytes_total);
    // Mismo código en ambas pantallas, y nada escrito antes de aceptar.
    let code = a.state(&id, State::Asking).await.code;
    assert!(code.len() == 7 && code == ask.code);
    assert!(!b.inbox().exists());

    b.accept(&id, None);
    let (va, vb) = (a.state(&id, State::Completed).await, b.state(&id, State::Completed).await);
    assert_eq!((va.files_done, va.bytes_done), (304, va.bytes_total));
    assert_eq!((vb.files_done, vb.bytes_done), (304, vb.bytes_total));
    same_tree(&a.dir.path().join("out"), &b.inbox());
    assert_eq!(fs::metadata(b.inbox().join("suelto.txt")).unwrap().modified().unwrap(), old);
    assert!(b.node.store().history()[0].files == 304 && a.node.store().history()[0].sent);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejection_writes_nothing_and_retry_asks_again() {
    let (a, b) = pair().await;
    let f = a.file("x.txt", b"x");
    let id = a.node.send(b.node.id(), vec![f]).await.unwrap();
    b.state(&id, State::Asking).await;
    b.node.command(&id, Cmd::Decide { accept: false, policy: None });
    a.state(&id, State::Rejected).await;
    b.state(&id, State::Rejected).await;
    assert!(!b.inbox().exists());
    a.node.command(&id, Cmd::Retry);
    b.state(&id, State::Asking).await;
    b.accept(&id, None);
    b.state(&id, State::Completed).await;
    a.state(&id, State::Completed).await;
    assert_eq!(fs::read(b.inbox().join("x.txt")).unwrap(), b"x");
}

#[tokio::test(flavor = "multi_thread")]
async fn duplicates_follow_the_choice() {
    let (a, b) = pair().await;
    fs::create_dir_all(b.inbox()).unwrap();
    for (choice, name, now, extra) in [
        (Duplicates::Rename, "r.txt", "viejo", true),
        (Duplicates::Replace, "p.txt", "nuevo", false),
        (Duplicates::Skip, "s.txt", "viejo", false),
    ] {
        fs::write(b.inbox().join(name), "viejo").unwrap();
        let files = vec![a.file(name, b"nuevo"), a.file(&format!("otro-{name}"), b"otro")];
        let id = a.node.send(b.node.id(), files).await.unwrap();
        assert_eq!(b.until(&id, "aviso de duplicado", |v| v.conflicts == 1).await.state, State::Asking);
        b.accept(&id, Some(choice));
        let v = a.state(&id, State::Completed).await;
        b.state(&id, State::Completed).await;
        assert_eq!(v.skipped, (choice == Duplicates::Skip) as usize);
        assert_eq!(fs::read_to_string(b.inbox().join(name)).unwrap(), now);
        let copy = b.inbox().join(name.replace('.', " (2)."));
        assert_eq!(copy.exists(), extra);
        assert_eq!(fs::read_to_string(b.inbox().join(format!("otro-{name}"))).unwrap(), "otro");
    }
    b.no_leftovers();
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_from_both_sides_then_cancel_cleans_up() {
    let (a, b) = pair().await;
    let f = a.file("g.bin", &noise(200_000_000));
    let id = a.node.send(b.node.id(), vec![f]).await.unwrap();
    b.state(&id, State::Asking).await;
    b.accept(&id, None);
    a.until(&id, "avance", |v| v.bytes_done > 0).await;
    b.node.command(&id, Cmd::Pause);
    let v = a.state(&id, State::Paused).await;
    assert!(!v.paused_here && b.state(&id, State::Paused).await.paused_here);
    a.node.command(&id, Cmd::Pause);
    a.until(&id, "pausa propia", |v| v.paused_here).await;
    b.node.command(&id, Cmd::Resume);
    b.until(&id, "reanudado aquí", |v| !v.paused_here).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let still = a.node.view(&id).unwrap();
    assert_eq!(still.state, State::Paused, "el otro lado no puede levantar mi pausa");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(a.node.view(&id).unwrap().bytes_done, still.bytes_done);
    a.node.command(&id, Cmd::Resume);
    a.until(&id, "avance tras pausa", |v| v.bytes_done > still.bytes_done).await;
    b.node.command(&id, Cmd::Cancel);
    a.state(&id, State::Cancelled).await;
    b.state(&id, State::Cancelled).await;
    b.no_leftovers();
    assert!(!b.inbox().join("g.bin").exists());
}

/// Un cable que se corta a mitad: la conexión pasa por aquí.
async fn cut_after(to: SocketAddr, bytes: usize) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut first = true;
        while let Ok((mut c, _)) = l.accept().await {
            let mut s = TcpStream::connect(to).await.unwrap();
            if std::mem::take(&mut first) {
                tokio::spawn(async move {
                    let (mut cr, mut cw) = c.split();
                    let (mut sr, mut sw) = s.split();
                    let mut buf = vec![0; 64 * 1024];
                    let up = async {
                        let mut n = 0;
                        while n < bytes {
                            let got = cr.read(&mut buf).await.unwrap_or(0);
                            if got == 0 || sw.write_all(&buf[..got]).await.is_err() {
                                break;
                            }
                            n += got;
                        }
                    };
                    tokio::select! { _ = up => {}, _ = tokio::io::copy(&mut sr, &mut cw) => {} }
                });
            } else {
                tokio::spawn(async move { tokio::io::copy_bidirectional(&mut c, &mut s).await });
            }
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cut_connection_continues_where_it_was() {
    let port = free_port();
    let (a, b) = (Side::new(port), Side::new(port));
    b.node.start().await.unwrap();
    let real: SocketAddr = ([127, 0, 0, 1], port).into();
    let wire = cut_after(real, 30_000_000).await;
    a.node.start().await.unwrap();
    // Un anuncio con el puerto del «cable» hace que «a» conecte a través de él.
    let udp = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let ad = serde_json::json!({"app":"nexodrop1","t":"here","id":b.node.id(),"name":"B","user":"","port":wire});
    let to_a = a.node.udp_addr().await.unwrap();
    tokio::time::sleep(Duration::from_millis(4500)).await; // tras los saludos iniciales
    udp.send_to(&serde_json::to_vec(&ad).unwrap(), to_a).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;

    let data = noise(60_000_000);
    let id = a.node.send(b.node.id(), vec![a.file("g.bin", &data)]).await.unwrap();
    b.state(&id, State::Asking).await;
    b.accept(&id, None);
    b.state(&id, State::Reconnecting).await;
    let kept = b.node.view(&id).unwrap().bytes_done;
    assert!(kept > 10_000_000, "solo {kept}");
    // Vuelve sin preguntar otra vez y sin empezar de cero.
    let again = b.state(&id, State::Transferring).await;
    assert!(again.bytes_done >= kept / 2, "{} < {kept}", again.bytes_done);
    b.state(&id, State::Completed).await;
    a.state(&id, State::Completed).await;
    assert!(fs::read(b.inbox().join("g.bin")).unwrap() == data);
    b.no_leftovers();
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_mid_transfer_leaves_nothing_behind() {
    let port = free_port();
    let (a, b) = (Side::new(port), Side::new(port));
    a.node.start().await.unwrap();
    b.node.start().await.unwrap();
    while a.node.peers().await.is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let id = a.node.send(b.node.id(), vec![a.file("g.bin", &noise(300_000_000))]).await.unwrap();
    b.state(&id, State::Asking).await;
    b.accept(&id, None);
    b.until(&id, "avance", |v| v.bytes_done > 0).await;
    let t = Instant::now();
    b.node.stop().await;
    assert!(t.elapsed() < Duration::from_secs(6));
    a.state(&id, State::Cancelled).await;
    b.no_leftovers();
    // «bye» retira el equipo enseguida, sin esperar a las comprobaciones.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(a.node.peers().await.is_empty());
    a.node.stop().await;
    // Puertos libres: no queda ningún socket abierto.
    UdpSocket::bind(("127.0.0.1", port)).unwrap();
    std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
}

fn offer(path: &str, size: u64) -> Offer {
    Offer {
        v: 1,
        transfer_id: "ab".repeat(16),
        name: "malo".into(),
        user: "".into(),
        files: vec![FileMeta { path: path.into(), size, modified: None }],
        dirs: vec![],
    }
}

async fn next(link: &mut cm::Link) -> Control {
    match tokio::time::timeout(Duration::from_secs(5), link.rx.recv()).await.unwrap().unwrap().unwrap() {
        Frame::Control(c) => c,
        f => panic!("{f:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hostile_peers_are_stopped() {
    let port = free_port();
    let b = Side::new(port);
    b.node.start().await.unwrap();
    let d = tempfile::tempdir().unwrap();
    let evil = Identity::load_or_create(d.path()).unwrap();
    let addr = vec![([127, 0, 0, 1], port).into()];

    // Certificado distinto del anunciado.
    assert!(matches!(cm::dial(&evil, &"0".repeat(64), addr.clone()).await, Err(DialError::WrongIdentity)));

    // Ruta que intenta salir de la carpeta: ni siquiera se pregunta.
    let mut link = cm::dial(&evil, b.node.id(), addr.clone()).await.ok().unwrap();
    link.send(Control::Offer(offer("../../fuera.txt", 3))).await.unwrap();
    assert!(matches!(next(&mut link).await, Control::Answer { accepted: false, .. }));
    assert!(b.node.views().is_empty());

    // Contenido alterado: no llega a la carpeta de destino.
    let o = offer("a.txt", 3);
    let mut link = cm::dial(&evil, b.node.id(), addr.clone()).await.ok().unwrap();
    link.send(Control::Offer(o.clone())).await.unwrap();
    b.state(&o.transfer_id, State::Asking).await;
    b.accept(&o.transfer_id, None);
    assert!(matches!(next(&mut link).await, Control::Answer { accepted: true, .. }));
    link.send(Control::FileStart { index: 0, offset: 0 }).await.unwrap();
    link.tx.send(Frame::Data(b"xyz".to_vec())).await.unwrap();
    link.send(Control::FileEnd { index: 0, sha256: "00".repeat(32) }).await.unwrap();
    assert!(matches!(next(&mut link).await, Control::FileResult { ok: false, .. }));
    // Más bytes de los anunciados: se corta.
    link.send(Control::FileStart { index: 0, offset: 0 }).await.unwrap();
    link.tx.send(Frame::Data(vec![0; 4000])).await.unwrap();
    b.state(&o.transfer_id, State::Failed).await;
    assert!(!b.inbox().join("a.txt").exists());
    b.no_leftovers();

    // Datos sin haber sido aceptado.
    let mut o = offer("b.txt", 3);
    o.transfer_id = "cd".repeat(16);
    let link = cm::dial(&evil, b.node.id(), addr).await.ok().unwrap();
    link.send(Control::Offer(o.clone())).await.unwrap();
    b.state(&o.transfer_id, State::Asking).await;
    link.tx.send(Frame::Data(vec![1, 2, 3])).await.unwrap();
    b.until(&o.transfer_id, "fin", |v| v.state.ended()).await;
    assert!(!b.inbox().join("b.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn confirmation_and_size_limit() {
    let (a, b) = pair().await;
    b.set(|s| s.confirm = Confirm::Unknown).await;
    let id = a.node.send(b.node.id(), vec![a.file("1.txt", b"1")]).await.unwrap();
    b.state(&id, State::Asking).await; // primera vez: siempre pregunta
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(b.node.view(&id).unwrap().state, State::Asking);
    b.accept(&id, None);
    b.state(&id, State::Completed).await;
    let id = a.node.send(b.node.id(), vec![a.file("2.txt", b"2")]).await.unwrap();
    b.state(&id, State::Completed).await;
    // Límite de 1 GB con un archivo disperso de 1,1 GB.
    b.set(|s| s.max_gb = 1).await;
    let big = a.file("big.bin", b"");
    fs::File::options().write(true).open(&big).unwrap().set_len(1_200_000_000).unwrap();
    let id = a.node.send(b.node.id(), vec![big]).await.unwrap();
    a.state(&id, State::Rejected).await;
    b.state(&id, State::Rejected).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn both_directions_at_once() {
    let (a, b) = pair().await;
    let (da, db) = (noise(40_000_000), noise(30_000_000));
    let x = a.node.send(b.node.id(), vec![a.file("de-a.bin", &da)]).await.unwrap();
    let y = b.node.send(a.node.id(), vec![b.file("de-b.bin", &db)]).await.unwrap();
    b.state(&x, State::Asking).await;
    a.state(&y, State::Asking).await;
    b.accept(&x, None);
    a.accept(&y, None);
    b.state(&x, State::Completed).await;
    a.state(&y, State::Completed).await;
    assert!(fs::read(b.inbox().join("de-a.bin")).unwrap() == da);
    assert!(fs::read(a.inbox().join("de-b.bin")).unwrap() == db);
}
