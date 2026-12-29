use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::unix::net::{UnixListener, UnixStream};
use std::thread;
use std::time::{Duration, Instant};

use rex_client::*;

use crate::client::Client;
use crate::folder::{Folder, soon};
use crate::server::{Proxy, Server};

/// Answers each connection with what it said, once it has said all of it.
fn echo() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming() {
            thread::spawn(move || {
                let mut stream = stream.unwrap();
                let mut said = Vec::new();
                if stream.read_to_end(&mut said).is_ok() {
                    let _ = stream.write_all(&said);
                }
            });
        }
    });
    port
}

/// Says this, ends its side, then reads the answer.
fn ask(address: &str, text: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect(address)?;
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    stream.write_all(text)?;
    stream.shutdown(Shutdown::Write)?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    Ok(answer)
}

struct Place {
    client: Client,
    session: SessionId,
}

impl Place {
    fn new(socket: &std::path::Path) -> Self {
        let client = Client::connect(socket);
        let (session, _) = client.session("tunnels", &BlockSpec::command(&["cat"]));
        Place { client, session }
    }

    fn open(&self, route: Route) -> Result<Tunnel> {
        self.client.rex.open_tunnel(&self.session, route).wait()
    }

    fn both(&self, port: u16) -> [Tunnel; 2] {
        let (listen, target) = (Listen::port(0), Target::port(port));
        let to = Route::ToServer {
            listen: listen.clone(),
            target: target.clone(),
        };
        let from = Route::FromServer { listen, target };
        [self.open(to).unwrap(), self.open(from).unwrap()]
    }
}

#[test]
#[ignore = "needs the rex command"]
fn many_connections_go_both_ways() {
    let server = Server::start();
    let place = Place::new(&server.socket());
    for tunnel in place.both(echo()) {
        let address = tunnel.state().address;
        assert!(address.starts_with("127.0.0.1:"), "{address}");
        let asking: Vec<_> = (0..300_usize)
            .map(|number| {
                let address = address.clone();
                thread::spawn(move || {
                    let text = number.to_string().repeat(1 + number * 100);
                    assert!(ask(&address, text.as_bytes()).unwrap() == text.as_bytes());
                })
            })
            .collect();
        for asking in asking {
            asking.join().unwrap();
        }
        soon("the end of the connections", || {
            tunnel.state().connections == 0
        });
        assert_eq!(tunnel.state().last_error, None);
        drop(tunnel);
        soon("the end of the tunnel", || ask(&address, b"x").is_err());
    }
}

#[test]
#[ignore = "needs the rex command"]
fn a_broken_connection_is_not_a_normal_end() {
    let server = Server::start();
    let place = Place::new(&server.socket());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    for tunnel in place.both(port) {
        let address = tunnel.state().address;
        // The target leaves in the middle.
        let mut near = TcpStream::connect(&address).unwrap();
        let (far, _) = listener.accept().unwrap();
        rustix::net::sockopt::set_socket_linger(&far, Some(Duration::ZERO)).unwrap();
        drop(far);
        assert!(near.read(&mut [0]).is_err());

        // The one who connected leaves.
        let near = TcpStream::connect(&address).unwrap();
        let (mut far, _) = listener.accept().unwrap();
        rustix::net::sockopt::set_socket_linger(&near, Some(Duration::ZERO)).unwrap();
        drop(near);
        assert!(far.read(&mut [0]).is_err());
        soon("the end of the connections", || {
            tunnel.state().connections == 0
        });
    }
    // Nobody at the target.
    drop(listener);
    for tunnel in place.both(port) {
        let answer = ask(&tunnel.state().address, b"hi");
        assert!(answer.is_err(), "{answer:?}");
        soon("the reason", || tunnel.state().last_error.is_some());
        assert_eq!(tunnel.state().phase, TunnelPhase::Open);
    }
}

#[test]
#[ignore = "needs the rex command"]
fn a_slow_reader_makes_the_other_side_wait() {
    let server = Server::start();
    let place = Place::new(&server.socket());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    for tunnel in place.both(port) {
        let mut near = TcpStream::connect(tunnel.state().address).unwrap();
        let (mut far, _) = listener.accept().unwrap();
        near.set_write_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut sent = 0;
        while let Ok(count) = near.write(&[7; 64 * 1024]) {
            sent += count;
            assert!(sent < 100_000_000, "nothing waits");
        }
        // The other direction still works.
        far.write_all(b"hello").unwrap();
        let mut hello = [0; 5];
        near.read_exact(&mut hello).unwrap();
        near.shutdown(Shutdown::Write).unwrap();
        let mut came = Vec::new();
        far.read_to_end(&mut came).unwrap();
        assert_eq!(came.len(), sent);
    }
}

#[test]
#[ignore = "needs the rex command"]
fn a_tunnel_comes_back_with_the_server() {
    let mut server = Server::start();
    let proxy = Proxy::start(&server);
    let place = Place::new(&proxy.socket);
    let tunnels = place.both(echo());
    let works = |tunnel: &Tunnel| {
        soon("the tunnel", || {
            let answer = ask(&tunnel.state().address, b"hi");
            answer.is_ok_and(|answer| answer == b"hi")
        });
    };
    let mut open = TcpStream::connect(tunnels[0].state().address).unwrap();
    open.write_all(b"half of a ").unwrap();
    soon("a connection", || tunnels[0].state().connections == 1);
    proxy.cut();
    // What was going through ends with an error.
    assert!(open.read(&mut [0]).is_err());
    tunnels.iter().for_each(works);

    server.stop();
    soon("the news", || {
        tunnels[1].state().phase == TunnelPhase::Waiting
    });
    server.run();
    tunnels.iter().for_each(works);
    assert_eq!(tunnels[1].state().phase, TunnelPhase::Open);
}

#[test]
#[ignore = "needs the rex command"]
fn someone_else_can_close_a_tunnel() {
    let server = Server::start();
    let place = Place::new(&server.socket());
    let rex = &place.client.rex;
    let tunnels = place.both(echo());
    let request = serde_json::json!({ "session_id": place.session });
    let list = rex.call("session.list_blocks", request).wait().unwrap();
    for block in list["blocks"].as_array().unwrap() {
        if block["placement"] == "detached" {
            let request =
                serde_json::json!({"session_id": place.session, "block_id": block["block_id"]});
            rex.call("block.close", request).wait().unwrap();
        }
    }
    for tunnel in &tunnels {
        soon("the end", || tunnel.state().phase == TunnelPhase::Closed);
        assert!(ask(&tunnel.state().address, b"hi").is_err());
    }
}

#[test]
#[ignore = "needs the rex command"]
fn leaving_closes_the_tunnels_on_the_server() {
    let server = Server::start();
    let place = Place::new(&server.socket());
    let _tunnels = place.both(echo());
    let other = Client::connect(&server.socket());
    let detached = || {
        let request = serde_json::json!({ "session_id": place.session });
        let list = other.rex.call("session.list_blocks", request).wait();
        let list = list.unwrap();
        let mut blocks = list["blocks"].as_array().unwrap().iter();
        blocks.any(|block| block["placement"] == "detached")
    };
    assert!(detached());
    place.client.rex.close();
    soon("the end", || !detached());
}

#[test]
#[ignore = "needs the rex command"]
fn unix_sockets_and_taken_ports() {
    let server = Server::start();
    let place = Place::new(&server.socket());
    let folder = server.folder.join("sockets");
    std::fs::create_dir(&folder).unwrap();
    let target = folder.join("target");
    let listener = UnixListener::bind(&target).unwrap();
    let there = folder.join("deep/there");
    let here = folder.join("here");
    // Left by a program that was killed.
    drop(UnixListener::bind(&here).unwrap());
    let to = Route::ToServer {
        listen: Listen::Socket(here.clone()),
        target: Target::Socket(target.clone()),
    };
    let from = Route::FromServer {
        listen: Listen::Socket(there.clone()),
        target: Target::Socket(target.clone()),
    };
    let tunnels = [
        (place.open(to.clone()).unwrap(), &here),
        (place.open(from).unwrap(), &there),
    ];
    for (tunnel, path) in tunnels {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(tunnel.state().address, path.display().to_string());
        let mode = std::fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let mut near = UnixStream::connect(path).unwrap();
        near.write_all(b"hi").unwrap();
        near.shutdown(Shutdown::Write).unwrap();
        // Who asks for a path that is taken tries it: that comes here too, and says nothing.
        let next = || {
            let (mut far, _) = listener.accept().unwrap();
            let mut said = String::new();
            far.read_to_string(&mut said).unwrap();
            (far, said)
        };
        let (mut far, mut said) = next();
        while said.is_empty() {
            (far, said) = next();
        }
        assert_eq!(said, "hi");
        far.write_all(b"yes").unwrap();
        drop(far);
        near.read_to_string(&mut said).unwrap();
        assert_eq!(said, "hiyes");
        // One that is in use is left alone.
        let taken = place.open(to.clone());
        assert_eq!(taken.is_err(), path == &here);
        drop(tunnel);
        soon("the end of the socket", || !path.exists());
    }

    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let (listen, target) = (Listen::port(port), Target::port(1));
    let to = Route::ToServer {
        listen: listen.clone(),
        target: target.clone(),
    };
    for route in [to, Route::FromServer { listen, target }] {
        let error = place.open(route).err().expect("the port is taken");
        println!("{error:?}");
    }
}

#[test]
#[ignore = "needs the rex command"]
fn terminals_use_our_ssh_agent() {
    let server = Server::start();
    let place = Place::new(&server.socket());
    let disk = Folder::new();
    let agent = disk.folder("").join("agent");
    let listener = UnixListener::bind(&agent).unwrap();
    let tunnel = place.open(Route::SshAgent(agent)).unwrap();
    let script = "sleep 0.5; ssh-add -l; exec cat";
    let command = BlockSpec::command(&["sh", "-c", script]);
    let rex = &place.client.rex;
    rex.new_window(&place.session, &command, true).unwrap();
    let (mut asked, _) = listener.accept().unwrap();
    // The length of the question, then its kind: which keys are there?
    let mut question = [0; 5];
    asked.read_exact(&mut question).unwrap();
    assert_eq!(question, [0, 0, 0, 1, 11]);
    drop(tunnel);
}

/// `cargo test -p rex-client --release --test live tunnel::speed -- --ignored --nocapture`
#[test]
#[ignore = "needs the rex command"]
fn speed() {
    const SIZE: usize = 1024 * 1024 * 1024;
    let server = Server::start();
    let place = Place::new(&server.socket());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    for (name, tunnel) in ["to", "from"].into_iter().zip(place.both(port)) {
        let mut near = TcpStream::connect(tunnel.state().address).unwrap();
        let (mut far, _) = listener.accept().unwrap();
        let sending = thread::spawn(move || {
            let part = vec![1; 64 * 1024];
            for _ in 0..SIZE / part.len() {
                near.write_all(&part).unwrap();
            }
        });
        let start = Instant::now();
        let (mut part, mut came) = (vec![0; 64 * 1024], 0);
        while came < SIZE {
            came += far.read(&mut part).unwrap();
        }
        sending.join().unwrap();
        let speed = SIZE as f64 / start.elapsed().as_secs_f64() / 1e6;
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let memory = status.lines().find(|line| line.starts_with("VmHWM"));
        let memory = memory.unwrap();
        println!("tunnel {name} the server: {speed:.0} MB/s, most memory: {memory}");
    }
}
