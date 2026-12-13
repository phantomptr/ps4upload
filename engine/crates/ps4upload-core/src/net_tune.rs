//! Socket settings for connections that send a lot.

/// How much Windows may hold for a connection that has not been acknowledged yet. Its default
/// (64 KiB) is all that travels in one round trip, which can hold a fast network to a fraction of
/// its speed. Other systems grow theirs by themselves, and stop doing so once it is set.
#[cfg(windows)]
const SEND_BUFFER: usize = 4 << 20;

/// Set up a connection this computer sends a package over: the end of an answer goes out at once,
/// and on Windows more of it may be on its way. A setting the system refuses is left as it was.
pub fn for_sending<'s>(socket: impl Into<socket2::SockRef<'s>>) {
    let s = socket.into();
    let _ = s.set_tcp_nodelay(true);
    #[cfg(windows)]
    let _ = s.set_send_buffer_size(SEND_BUFFER);
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sending_connection_does_not_wait_to_fill_a_packet() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let c = std::net::TcpStream::connect(l.local_addr().unwrap()).unwrap();
        super::for_sending(&c);
        assert!(c.nodelay().unwrap());
    }
}
